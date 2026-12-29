// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/sftp.rs at 00303a5, adapted for Hold.

//! An open SFTP session (spec, « Ce qui tourne hors du fil de la fenêtre »): its listings in
//! batches, its operations on the server's files, its health.
//!
//! - 20 s per request; « répond lentement » after [`SLOW_SECONDS`] without an answer.
//! - Kept alive every 30 s; closed after 15 min unused, and opened again at the next request.
//! - Lost (no answer, the connection closed): tried again after 2 s, 5 s, 15 s
//!   ([`RETRY_SECONDS`]), then left to « Reconnecter ».
//! - Nothing that changes the server is sent twice: a request lost halfway may have done its
//!   part, and the engine decides.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::listing::ListError;
use hold_core::ops::Stamp;
use hold_core::remote::Health;
use hold_core::remote::session::{LOST_TRIES, RETRY_SECONDS, SLOW_SECONDS};
use hold_engine::remote::{RemoteError, Session};
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::protocol::{FileAttributes, OpenFlags, Packet, SftpHandle, Status, StatusCode};
use tokio::task::JoinHandle;

use super::{Link, Params, open_within, wire};
use crate::ssh::lock;

/// How long a session may stay unused before it closes (spec, **(R)**).
const IDLE: Duration = Duration::from_secs(15 * 60);
/// How often an unused session is looked at.
const IDLE_LOOK: Duration = Duration::from_secs(60);
/// The bytes of one read or write request (OpenSSH takes up to 256 KiB).
const CHUNK: u32 = 64 * 1024;
/// The requests of one transfer under way at once.
const WINDOW: usize = 16;

/// An open SFTP session.
pub struct SftpSession {
    inner: Arc<Inner>,
}

struct Inner {
    /// The server and the way to it, to connect to it again.
    params: Params,
    /// The connection; `None` closed (unused) or lost.
    link: Mutex<Option<Arc<Link>>>,
    /// `Some(tries)` while lost.
    lost: Mutex<Option<u8>>,
    asks: Mutex<Asks>,
    /// When it was last used.
    used: Mutex<Instant>,
    /// Whether a rename refuses a name taken, once known.
    refuses: Mutex<Option<bool>>,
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

impl SftpSession {
    /// The session of `link`, which keeps itself: closed when unused, tried again when lost.
    pub(super) fn start(params: Params, link: Link) -> Arc<Self> {
        let inner = Arc::new(Inner {
            params,
            link: Mutex::new(Some(Arc::new(link))),
            lost: Mutex::new(None),
            asks: Mutex::new(Asks {
                waiting: 0,
                since: Instant::now(),
            }),
            used: Mutex::new(Instant::now()),
            refuses: Mutex::new(None),
        });
        crate::runtime().spawn(close_unused(Arc::downgrade(&inner)));
        Arc::new(Self { inner })
    }
}

/// Closes the session of `inner` once unused for [`IDLE`]; ends with it.
async fn close_unused(inner: Weak<Inner>) {
    loop {
        tokio::time::sleep(IDLE_LOOK).await;
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let idle = lock(&inner.used).elapsed() >= IDLE && lock(&inner.asks).waiting == 0;
        if idle {
            lock(&inner.link).take();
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
        if let Ok(link) = open_within(&strong.params, None, None, &mut |_: &str| {}).await {
            *lock(&strong.link) = Some(Arc::new(link));
            *lock(&strong.lost) = None;
            return;
        }
        *lock(&strong.lost) = Some(done);
    }
}

impl Inner {
    /// The connection, opened again when it was closed unused or by the server.
    fn link(self: &Arc<Self>) -> Result<Arc<Link>, RemoteError> {
        if lock(&self.lost).is_some() {
            return Err(RemoteError::Lost);
        }
        *lock(&self.used) = Instant::now();
        let kept = lock(&self.link).clone();
        if let Some(link) = kept.as_ref().filter(|l| !l.handle.is_closed()) {
            return Ok(link.clone());
        }
        match crate::runtime().block_on(open_within(&self.params, None, None, &mut |_: &str| {})) {
            Ok(link) => {
                let link = Arc::new(link);
                *lock(&self.link) = Some(link.clone());
                Ok(link)
            }
            Err(_) => {
                self.lose(kept.as_ref());
                Err(RemoteError::Lost)
            }
        }
    }

    /// The connection `failed` no longer answers (`None`: there was none, and none opens): the
    /// session is tried again. Unless it has another one by now: a request that failed late, on
    /// the connection it began with, says nothing of the new one.
    fn lose(self: &Arc<Self>, failed: Option<&Arc<Link>>) {
        let mut lost = lock(&self.lost);
        if lost.is_some() {
            return;
        }
        let mut link = lock(&self.link);
        let current = match (link.as_ref(), failed) {
            (Some(link), Some(failed)) => Arc::ptr_eq(link, failed),
            (None, None) => true,
            _ => false,
        };
        if !current {
            return;
        }
        *lost = Some(0);
        link.take();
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

    /// `request`, counted while it waits for its answer.
    async fn asked<T>(&self, request: impl Future<Output = T>) -> T {
        let _ask = self.ask();
        request.await
    }

    /// What the failure of an operation on `link` is; a lost connection is tried again.
    fn fault(self: &Arc<Self>, link: &Arc<Link>, e: &SftpError) -> RemoteError {
        match e {
            SftpError::Status(status) => match status.status_code {
                StatusCode::NoSuchFile => RemoteError::NotFound,
                StatusCode::PermissionDenied => RemoteError::Denied(says(status)),
                StatusCode::NoConnection | StatusCode::ConnectionLost => {
                    self.lose(Some(link));
                    RemoteError::Lost
                }
                _ => RemoteError::Other(says(status)),
            },
            e if cut(e) => {
                self.lose(Some(link));
                RemoteError::Lost
            }
            e => RemoteError::Other(e.to_string()),
        }
    }

    /// What the failure of a listing on `link` is; a lost connection is tried again.
    fn list_fault(self: &Arc<Self>, link: &Arc<Link>, e: &SftpError) -> ListError {
        match self.fault(link, e) {
            RemoteError::NotFound => ListError::NotFound,
            RemoteError::Denied(_) => ListError::AccessDenied,
            RemoteError::Lost => ListError::ServerSilent,
            _ => match e {
                SftpError::Status(status) => ListError::Os(status.status_code as u32),
                _ => ListError::ServerSilent,
            },
        }
    }

    /// Whether something is at `path` (a link itself, even broken).
    async fn taken(&self, link: &Link, path: &str) -> bool {
        self.asked(link.list.lstat(path)).await.is_ok()
    }

    /// Tells whether this server's rename refuses a name taken: two names of its own in `dir`,
    /// one renamed onto the other, both deleted. `None` when they could not be made there (a
    /// home folder the account cannot write in, as OpenSSH's chroot has).
    async fn probe(&self, link: &Link, dir: &str) -> Option<bool> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let base = join(dir, &format!(".hold-probe-{}-{stamp}", std::process::id()));
        let (a, b) = (format!("{base}-a"), format!("{base}-b"));
        let made = create(link, &a).await.is_ok() && create(link, &b).await.is_ok();
        let refuses = if made {
            Some(
                self.asked(link.list.rename(a.as_str(), b.as_str()))
                    .await
                    .is_err(),
            )
        } else {
            None
        };
        let _ = link.list.remove(a.as_str()).await;
        let _ = link.list.remove(b.as_str()).await;
        refuses
    }
}

/// Whether a request failed because the connection is gone. The channel closed under a request:
/// russh-sftp 4 drops its answer's sender, as seen against OpenSSH when the connection is cut
/// (tests/atmoz.rs); closed before it, it is not sent.
fn cut(e: &SftpError) -> bool {
    match e {
        SftpError::Timeout | SftpError::IO(_) => true,
        SftpError::UnexpectedBehavior(m) => {
            m == "sender dropped" || m == "session closed" || m.starts_with("SendError")
        }
        _ => false,
    }
}

/// Makes the empty file `path`, never over one there.
async fn create(link: &Link, path: &str) -> Result<(), SftpError> {
    let flags = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
    let handle = link.list.open(path, flags, FileAttributes::empty()).await?;
    link.list.close(handle.handle).await.map(|_| ())
}

/// What a server's refusal says, once: OpenSSH sends the status's own name as its message.
fn says(status: &Status) -> String {
    let code = status.status_code.to_string();
    let message = status.error_message.trim();
    if message.is_empty() || message.eq_ignore_ascii_case(&code) {
        code
    } else {
        message.to_string()
    }
}

/// Whether a server's name can stand for one item of the folder: a name holding `/`, `\` or
/// `:` would not stay under it.
pub(crate) fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
}

/// An entry as the list shows it; names starting with a dot are hidden, as Unix keeps them.
pub(super) fn entry(name: &str, a: &FileAttributes) -> Entry {
    let dir = a.is_dir();
    let flags = if dir { attrs::DIRECTORY } else { 0 }
        | if name.starts_with('.') {
            attrs::HIDDEN
        } else {
            0
        };
    let kind = if dir { EntryKind::Dir } else { EntryKind::File };
    let size = if dir { 0 } else { a.size.unwrap_or(0) };
    Entry::new(name, kind, size, modified_ms(a), flags)
}

fn modified_ms(a: &FileAttributes) -> i64 {
    a.mtime.map_or(0, |t| i64::from(t) * 1000)
}

/// `name` in the folder `dir` on the server.
pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// The server's path of `path`: empty, `~` or `/~…` is in the home folder.
pub(crate) fn on_server(home: &str, path: &str) -> String {
    let rest = match path {
        "" | "~" | "/~" => return home.to_string(),
        p => p.strip_prefix("/~/").or_else(|| p.strip_prefix("~/")),
    };
    match rest {
        Some(rest) => join(home, rest),
        None => path.to_string(),
    }
}

impl Session for SftpSession {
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
            let handle = match inner.asked(link.list.opendir(dir.as_str())).await {
                Ok(h) => h.handle,
                Err(e) => {
                    // a file opened as a folder
                    if let Ok(a) = inner.asked(link.list.stat(dir.as_str())).await
                        && !a.attrs.is_dir()
                    {
                        return Err(ListError::NotADirectory);
                    }
                    return Err(inner.list_fault(&link, &e));
                }
            };
            let mut count = 0;
            let mut out = Vec::new();
            let listed = loop {
                if cancelled() {
                    break Err(ListError::Cancelled);
                }
                let files = match inner.asked(link.list.readdir(handle.clone())).await {
                    Ok(name) => name.files,
                    Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => {
                        break Ok(());
                    }
                    Err(e) => break Err(inner.list_fault(&link, &e)),
                };
                for file in files {
                    if !safe_name(&file.filename) {
                        continue;
                    }
                    let mut a = file.attrs;
                    if a.is_symlink() {
                        // a link is listed as what it points to; a broken one stays a file
                        let target = join(&dir, &file.filename);
                        if let Ok(t) = inner.asked(link.list.stat(target)).await {
                            a = t.attrs;
                        }
                    }
                    out.push(entry(&file.filename, &a));
                    count += 1;
                    if out.len() >= batch.max(1) {
                        on_batch(std::mem::take(&mut out));
                    }
                }
            };
            let _ = link.list.close(handle).await;
            listed?;
            if !out.is_empty() {
                on_batch(out);
            }
            Ok(count)
        })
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
            let own = match inner.asked(link.list.lstat(path.as_str())).await {
                Ok(a) => a.attrs,
                Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => {
                    return Ok(None);
                }
                Err(e) => return Err(inner.fault(&link, &e)),
            };
            let a = if own.is_symlink() {
                inner
                    .asked(link.list.stat(path.as_str()))
                    .await
                    .map_or(own, |t| t.attrs)
            } else {
                own
            };
            Ok(Some(Stamp {
                dir: a.is_dir(),
                size: if a.is_dir() { 0 } else { a.size.unwrap_or(0) },
                modified_ms: modified_ms(&a),
                id: None,
            }))
        })
    }

    fn is_link(&self, path: &str) -> Result<bool, RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        crate::runtime().block_on(async {
            match inner.asked(link.list.lstat(path.as_str())).await {
                Ok(a) => Ok(a.attrs.is_symlink()),
                Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => Ok(false),
                Err(e) => Err(inner.fault(&link, &e)),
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
            let handle = inner
                .asked(
                    link.transfer
                        .open(path.as_str(), OpenFlags::READ, FileAttributes::empty()),
                )
                .await
                .map_err(|e| inner.fault(&link, &e))?
                .handle;
            let read = read_from(inner, &link, &handle, from, out, cancelled).await;
            let _ = link.transfer.close(handle).await;
            read
        })
    }

    fn write(
        &self,
        path: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        crate::runtime().block_on(async {
            let flags = if from == 0 {
                OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE
            } else {
                OpenFlags::WRITE
            };
            let opened = inner
                .asked(
                    link.transfer
                        .open(path.as_str(), flags, FileAttributes::empty()),
                )
                .await;
            let handle = match opened {
                Ok(h) => h.handle,
                Err(e) => {
                    if from == 0 && inner.taken(&link, &path).await {
                        return Err(RemoteError::Exists);
                    }
                    return Err(inner.fault(&link, &e));
                }
            };
            let written = write_from(inner, &link, &handle, from, data, cancelled).await;
            let closed = link.transfer.close(handle).await;
            let written = written?;
            closed.map_err(|e| inner.fault(&link, &e))?;
            Ok(written)
        })
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let (from, to) = (on_server(&link.home, from), on_server(&link.home, to));
        crate::runtime().block_on(async {
            // (not known yet: asked in the folder renamed in, which the account writes in)
            let known = *lock(&inner.refuses);
            let refuses = match known {
                Some(known) => known,
                None => {
                    let dir = to
                        .rsplit_once('/')
                        .map_or("/", |(d, _)| if d.is_empty() { "/" } else { d });
                    let found = inner.probe(&link, dir).await;
                    if let Some(found) = found {
                        *lock(&inner.refuses) = Some(found);
                    }
                    found.unwrap_or(false)
                }
            };
            // (a server that renames over a name taken is asked first: never over it)
            if !refuses && inner.taken(&link, &to).await {
                return Err(RemoteError::Exists);
            }
            match inner
                .asked(link.list.rename(from.as_str(), to.as_str()))
                .await
            {
                Ok(_) => Ok(()),
                Err(e) => {
                    if matches!(&e, SftpError::Status(s) if s.status_code == StatusCode::Failure)
                        && inner.taken(&link, &to).await
                    {
                        return Err(RemoteError::Exists);
                    }
                    Err(inner.fault(&link, &e))
                }
            }
        })
    }

    fn refuses_taken_names(&self) -> bool {
        let home = match self.inner.link() {
            Ok(link) => link.home.clone(),
            Err(_) => return lock(&self.inner.refuses).unwrap_or(false),
        };
        self.refuses_taken_names_in(&home)
    }

    fn refuses_taken_names_in(&self, folder: &str) -> bool {
        let inner = &self.inner;
        if let Some(known) = *lock(&inner.refuses) {
            return known;
        }
        let Ok(link) = inner.link() else {
            return false;
        };
        let dir = on_server(&link.home, folder);
        match crate::runtime().block_on(inner.probe(&link, &dir)) {
            Some(known) => {
                *lock(&inner.refuses) = Some(known);
                known
            }
            // (not known here: the first rename asks in its own folder)
            None => false,
        }
    }

    fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        crate::runtime().block_on(async {
            inner
                .asked(link.list.remove(path.as_str()))
                .await
                .map(|_| ())
                .map_err(|e| inner.fault(&link, &e))
        })
    }

    fn remove_dir(&self, path: &str) -> Result<(), RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        crate::runtime().block_on(async {
            inner
                .asked(link.list.rmdir(path.as_str()))
                .await
                .map(|_| ())
                .map_err(|e| inner.fault(&link, &e))
        })
    }

    fn make_dir(&self, path: &str) -> Result<(), RemoteError> {
        let inner = &self.inner;
        let link = inner.link()?;
        let path = on_server(&link.home, path);
        crate::runtime().block_on(async {
            match inner
                .asked(link.list.mkdir(path.as_str(), FileAttributes::empty()))
                .await
            {
                Ok(_) => Ok(()),
                Err(e) => {
                    if inner.taken(&link, &path).await {
                        return Err(RemoteError::Exists);
                    }
                    Err(inner.fault(&link, &e))
                }
            }
        })
    }

    fn free_space(&self, path: &str) -> Option<u64> {
        let inner = &self.inner;
        let link = inner.link().ok()?;
        let path = on_server(&link.home, path);
        let fs = crate::runtime()
            .block_on(inner.asked(link.list.statvfs(path.as_str())))
            .ok()?;
        let unit = if fs.fragment_size > 0 {
            fs.fragment_size
        } else {
            fs.block_size
        };
        Some(fs.blocks_avail.saturating_mul(unit))
    }

    fn check_file(&self, path: &str, length: u64) -> Option<[u8; 32]> {
        if length == 0 {
            return Some(wire::empty_hash());
        }
        let inner = &self.inner;
        let link = inner.link().ok()?;
        let path = on_server(&link.home, path);
        let request = wire::check_file_request(&path, length);
        let answer = crate::runtime()
            .block_on(inner.asked(link.list.extended(wire::CHECK_FILE, request)))
            .ok()?;
        match answer {
            Packet::ExtendedReply(reply) => wire::check_file_reply(&reply.data),
            _ => None,
        }
    }
}

type Pending<T> = VecDeque<(u64, JoinHandle<Result<T, SftpError>>)>;

fn stop<T>(pending: &mut Pending<T>) {
    for (_, task) in pending.drain(..) {
        task.abort();
    }
}

/// Reads the file of `handle` from `from` into `out`, [`WINDOW`] requests at once.
async fn read_from(
    inner: &Arc<Inner>,
    link: &Arc<Link>,
    handle: &SftpHandle,
    from: u64,
    out: &mut dyn Write,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64, RemoteError> {
    let mut pending: Pending<russh_sftp::protocol::Data> = VecDeque::new();
    let mut next = from;
    let mut written = 0;
    loop {
        while pending.len() < WINDOW {
            let (sftp, handle, at) = (link.transfer.clone(), handle.clone(), next);
            let task = tokio::spawn(async move { sftp.read(handle, at, CHUNK).await });
            pending.push_back((at, task));
            next += u64::from(CHUNK);
        }
        if cancelled() {
            stop(&mut pending);
            return Err(RemoteError::Cancelled);
        }
        let Some((at, task)) = pending.pop_front() else {
            return Ok(written);
        };
        let answer = inner
            .asked(task)
            .await
            .map_err(|e| RemoteError::Other(e.to_string()))?;
        match answer {
            Ok(data) => {
                let len = data.data.len() as u64;
                if let Err(e) = out.write_all(&data.data) {
                    stop(&mut pending);
                    return Err(RemoteError::Local(e.to_string()));
                }
                written += len;
                if len < u64::from(CHUNK) {
                    // a short answer: what follows is asked again from where it stopped
                    stop(&mut pending);
                    next = at + len;
                }
            }
            Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => {
                stop(&mut pending);
                return Ok(written);
            }
            Err(e) => {
                stop(&mut pending);
                return Err(inner.fault(link, &e));
            }
        }
    }
}

/// Writes `data` to the file of `handle` from `from` on, [`WINDOW`] requests at once; the
/// bytes the server took, in order.
async fn write_from(
    inner: &Arc<Inner>,
    link: &Arc<Link>,
    handle: &SftpHandle,
    from: u64,
    data: &mut dyn Read,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64, RemoteError> {
    let mut pending: Pending<Status> = VecDeque::new();
    let mut next = from;
    let mut written = 0;
    let mut ended = false;
    loop {
        while !ended && pending.len() < WINDOW {
            let mut buffer = vec![0; CHUNK as usize];
            let len = match fill(data, &mut buffer) {
                Ok(len) => len,
                Err(e) => {
                    stop(&mut pending);
                    return Err(RemoteError::Local(e.to_string()));
                }
            };
            if len == 0 {
                ended = true;
                break;
            }
            buffer.truncate(len);
            let (sftp, handle, at) = (link.transfer.clone(), handle.clone(), next);
            let task = tokio::spawn(async move { sftp.write(handle, at, buffer).await });
            pending.push_back((len as u64, task));
            next += len as u64;
        }
        if cancelled() {
            stop(&mut pending);
            return Err(RemoteError::Cancelled);
        }
        let Some((len, task)) = pending.pop_front() else {
            return Ok(written);
        };
        let answer = inner
            .asked(task)
            .await
            .map_err(|e| RemoteError::Other(e.to_string()))?;
        if let Err(e) = answer {
            stop(&mut pending);
            return Err(inner.fault(link, &e));
        }
        written += len;
    }
}

/// Fills `buffer` from `data` as far as it goes; the bytes read, fewer only at its end.
fn fill(data: &mut dyn Read, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut len = 0;
    while len < buffer.len() {
        match data.read(&mut buffer[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_is_where_an_empty_path_or_a_tilde_goes() {
        assert_eq!(on_server("/home/moi", ""), "/home/moi");
        assert_eq!(on_server("/home/moi", "~"), "/home/moi");
        assert_eq!(on_server("/home/moi", "/~"), "/home/moi");
        assert_eq!(on_server("/home/moi", "/~/www"), "/home/moi/www");
        assert_eq!(on_server("/home/moi", "~/www"), "/home/moi/www");
        assert_eq!(on_server("/home/moi", "/var/www"), "/var/www");
        assert_eq!(on_server("/", "/~/a"), "/a");
    }

    #[test]
    fn names_that_would_leave_the_folder_are_left_out() {
        for name in ["", ".", "..", "a/b", "a\\b", "C:", "a\u{1}"] {
            assert!(!safe_name(name), "{name:?}");
        }
        for name in [".bashrc", "Noël 01.jpg", "a..b"] {
            assert!(safe_name(name), "{name:?}");
        }
    }

    #[test]
    fn a_dot_hides_an_entry_and_a_folder_has_no_size() {
        let mut file = FileAttributes::empty();
        file.size = Some(42);
        file.mtime = Some(1_700_000_000);
        let e = entry(".env", &file);
        assert_eq!(e.kind, EntryKind::File);
        assert_eq!(e.size, 42);
        assert_eq!(e.modified_ms, 1_700_000_000_000);
        assert_eq!(e.attrs, attrs::HIDDEN);

        let mut dir = FileAttributes::empty();
        dir.set_dir(true);
        dir.size = Some(4096);
        let e = entry("www", &dir);
        assert_eq!(e.kind, EntryKind::Dir);
        assert_eq!(e.size, 0);
        assert_eq!(e.attrs, attrs::DIRECTORY);
    }

    #[test]
    fn a_refusal_says_its_words_once() {
        let status = |code, message: &str| Status {
            id: 0,
            status_code: code,
            error_message: message.into(),
            language_tag: String::new(),
        };
        assert_eq!(
            says(&status(StatusCode::PermissionDenied, "Permission denied")),
            "Permission denied"
        );
        assert_eq!(says(&status(StatusCode::Failure, "")), "Failure");
        assert_eq!(says(&status(StatusCode::Failure, "disk full")), "disk full");
    }

    /// The words are russh-sftp's own: an update that changes them fails here.
    #[test]
    fn a_request_on_a_closed_channel_is_a_lost_connection() {
        crate::runtime().block_on(async {
            let (near, far) = tokio::io::duplex(1024);
            let sftp = Arc::new(russh_sftp::client::RawSftpSession::new(near));
            let asking = tokio::spawn({
                let sftp = sftp.clone();
                async move { sftp.realpath(".").await }
            });
            tokio::time::sleep(Duration::from_millis(50)).await;
            drop(far);
            let under_way = asking.await.unwrap().unwrap_err();
            assert!(cut(&under_way), "{under_way:?}");
            let after = sftp.realpath(".").await.unwrap_err();
            assert!(cut(&after), "{after:?}");
        });
    }

    #[test]
    fn filling_reads_to_the_end() {
        let mut data: &[u8] = b"abcdefg";
        let mut buffer = [0u8; 4];
        assert_eq!(fill(&mut data, &mut buffer).unwrap(), 4);
        assert_eq!(fill(&mut data, &mut buffer).unwrap(), 3);
        assert_eq!(fill(&mut data, &mut buffer).unwrap(), 0);
    }
}
