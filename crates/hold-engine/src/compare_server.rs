//! Comparing with a server: the bytes of two files, one of them or both on a server, compared
//! as they come. Nothing of them stays on this PC: between two servers, one of the two files
//! passes through a folder of its own, deleted as soon as the answer is known.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use hold_core::remote::RemoteLocation;
use hold_core::state::FileSide;

use crate::remote::{RemoteDirs, RemoteError, Session};
use crate::remote_copy::SCRATCH_PREFIX;

/// One file to compare.
pub(crate) enum End {
    /// On the disk (or on a server Windows reaches itself, SMB).
    Disk(PathBuf),
    /// On a server Hold reaches, through its connection's open session.
    Server(Arc<dyn Session>, String),
}

impl End {
    /// The file at `path`.
    ///
    /// # Errors
    ///
    /// It is on a server whose session is not open.
    pub(crate) fn of(servers: &RemoteDirs, path: &Path) -> Result<Self, RemoteError> {
        match RemoteLocation::from_path(path) {
            None => Ok(Self::Disk(path.to_path_buf())),
            Some(at) => (servers.session(at.connection))
                .map(|s| Self::Server(s, at.path))
                .ok_or(RemoteError::Lost),
        }
    }
}

/// Why two files were not compared.
#[derive(Debug)]
pub(crate) enum Stop {
    /// By the person.
    Cancelled,
    /// The file of this side could not be read.
    Failed(FileSide, RemoteError),
}

/// Where `left` and `right` first differ (`None`: the same bytes). `received` is told the bytes
/// each piece from a server brought. `scratch` is where one file passes when both are on
/// servers.
///
/// # Errors
///
/// Stopped by `cancelled`, or one of the two could not be read.
pub(crate) fn first_difference(
    left: &End,
    right: &End,
    scratch: &Path,
    cancelled: &dyn Fn() -> bool,
    received: &mut dyn FnMut(u64),
) -> Result<Option<u64>, Stop> {
    match (left, right) {
        (End::Disk(local), End::Server(session, path)) => {
            let local = open(local, FileSide::Left)?;
            against(
                &**session,
                path,
                FileSide::Right,
                local,
                cancelled,
                received,
            )
        }
        (End::Server(session, path), End::Disk(local)) => {
            let local = open(local, FileSide::Right)?;
            against(&**session, path, FileSide::Left, local, cancelled, received)
        }
        // (one session at a time: the two sides may share one, which serves one read at once)
        (End::Server(first, from), End::Server(session, path)) => {
            let held = Held::new(scratch).map_err(|e| failed(FileSide::Left, &e))?;
            let mut file = File::create(&held.file).map_err(|e| failed(FileSide::Left, &e))?;
            let mut out = Counted {
                out: &mut file,
                received,
            };
            first
                .read(from, 0, &mut out, cancelled)
                .map_err(|e| stop(FileSide::Left, e, cancelled))?;
            drop(file);
            let local = open(&held.file, FileSide::Left)?;
            against(
                &**session,
                path,
                FileSide::Right,
                local,
                cancelled,
                received,
            )
        }
        (End::Disk(a), End::Disk(b)) => {
            let mut a = open(a, FileSide::Left)?;
            let b = open(b, FileSide::Right)?;
            let mut against = Against::new(b, received);
            io::copy(&mut a, &mut against)
                .map(|_| ())
                .or_else(|e| against.difference.map(|_| ()).ok_or(e))
                .map_err(|e| failed(FileSide::Left, &e))?;
            against.finish().map_err(|e| failed(FileSide::Right, &e))
        }
    }
}

/// Where the file `path` of `session` (on `side`) first differs from `local`, the other side's.
fn against(
    session: &dyn Session,
    path: &str,
    side: FileSide,
    local: File,
    cancelled: &dyn Fn() -> bool,
    received: &mut dyn FnMut(u64),
) -> Result<Option<u64>, Stop> {
    let other = match side {
        FileSide::Left => FileSide::Right,
        FileSide::Right => FileSide::Left,
    };
    let mut against = Against::new(local, received);
    let read = session.read(path, 0, &mut against, cancelled);
    // (the difference stops the read: the error it gives then is not one)
    if let Some(at) = against.difference {
        return Ok(Some(at));
    }
    if let Some(e) = against.failed.take() {
        return Err(failed(other, &e));
    }
    read.map_err(|e| stop(side, e, cancelled))?;
    against.finish().map_err(|e| failed(other, &e))
}

/// Compares what is written to it with what `local` reads.
struct Against<'r> {
    local: File,
    at: u64,
    difference: Option<u64>,
    /// Why `local` could not be read.
    failed: Option<io::Error>,
    buf: Vec<u8>,
    received: &'r mut dyn FnMut(u64),
}

impl<'r> Against<'r> {
    fn new(local: File, received: &'r mut dyn FnMut(u64)) -> Self {
        Self {
            local,
            at: 0,
            difference: None,
            failed: None,
            buf: Vec::new(),
            received,
        }
    }

    /// Once all was written: the first difference, `local` being longer included.
    fn finish(&mut self) -> io::Result<Option<u64>> {
        if self.difference.is_some() {
            return Ok(self.difference);
        }
        let mut more = [0];
        Ok((self.local.read(&mut more)? > 0).then_some(self.at))
    }

    /// As many bytes of `local` as `buf` takes, fewer only at its end.
    fn fill(&mut self) -> io::Result<usize> {
        let mut n = 0;
        while n < self.buf.len() {
            match self.local.read(&mut self.buf[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(n)
    }
}

impl Write for Against<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.resize(data.len(), 0);
        let n = match self.fill() {
            Ok(n) => n,
            Err(e) => {
                let kind = e.kind();
                self.failed = Some(e);
                return Err(io::Error::from(kind));
            }
        };
        (self.received)(data.len() as u64);
        let differs = (self.buf[..n].iter().zip(data))
            .position(|(a, b)| a != b)
            .or_else(|| (n < data.len()).then_some(n));
        if let Some(i) = differs {
            self.difference = Some(self.at + i as u64);
            return Err(io::Error::other("different"));
        }
        self.at += n as u64;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Writes to `out`, counting what goes through.
struct Counted<'r> {
    out: &'r mut File,
    received: &'r mut dyn FnMut(u64),
}

impl Write for Counted<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.out.write_all(data)?;
        (self.received)(data.len() as u64);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// A folder of its own in the scratch folder, deleted with what it holds when dropped; named
/// so that one left by Hold ending during a comparison is deleted at the next start.
struct Held {
    dir: PathBuf,
    file: PathBuf,
}

impl Held {
    fn new(scratch: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = scratch.join(format!(
            "{SCRATCH_PREFIX}compare-{}-{n}",
            std::process::id()
        ));
        fs::create_dir_all(&dir)?;
        let file = dir.join("file");
        Ok(Self { dir, file })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn open(path: &Path, side: FileSide) -> Result<File, Stop> {
    File::open(path).map_err(|e| failed(side, &e))
}

fn failed(side: FileSide, e: &io::Error) -> Stop {
    Stop::Failed(side, RemoteError::Local(e.to_string()))
}

fn stop(side: FileSide, e: RemoteError, cancelled: &dyn Fn() -> bool) -> Stop {
    match e {
        RemoteError::Cancelled => Stop::Cancelled,
        _ if cancelled() => Stop::Cancelled,
        e => Stop::Failed(side, e),
    }
}
