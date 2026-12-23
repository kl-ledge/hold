//! One file of an archive, read into memory.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use crate::drive::{Source, Taker};
use crate::error::{ArchiveError, Result, guarded};
use crate::format::known_kind;
use crate::list::{Found, single_found};
use crate::table::{Making, Stamp, normal, not_there};
use crate::{Secret, Table};

/// Reads the file `inner` (its path in the table) of the archive `file`: all of it, or
/// [`TooBig`](ArchiveError::TooBig) when it has more than `max` bytes, whatever the archive says.
/// Blocks; `cancelled` is asked about every 10 ms, on this thread.
///
/// The archive's directory is read again; a compressed tar and a solid archive are decoded up to
/// the file.
///
/// # Errors
///
/// Also the system's "no such file" for what the archive does not hold, or a folder.
pub fn read_member(
    file: &Path,
    inner: &str,
    max: u64,
    password: Option<&Secret>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>> {
    guarded(|| {
        if cancelled() {
            return Err(ArchiveError::Cancelled);
        }
        let kind = known_kind(file)?;
        let one = One {
            max,
            stop: AtomicBool::new(false),
            done: AtomicBool::new(false),
            got: Mutex::default(),
        };
        let (which, encrypted) = if kind.is_tar() {
            // (its table would decode all of it: made on the way instead)
            let table = Table::empty(kind, Stamp::of(file)?);
            let on_the_way = Which::Path {
                inner,
                table: Box::new(table),
                making: Making::default(),
            };
            (Mutex::new(Some(on_the_way)), false)
        } else if kind.is_single() {
            // (its table would decode all of it to tell the size)
            if normal(&single_found(file)?.name) != normal(inner) {
                return Err(not_there(inner));
            }
            (Mutex::new(Some(Which::Number(0, None))), false)
        } else {
            let table = Table::read(file, password, cancelled)?;
            let found = table.find(inner).filter(|&n| table.inside(n).is_none());
            let i = found.and_then(|n| table.member(n));
            let i = i.ok_or_else(|| not_there(inner))?;
            let member = &table.members[i];
            let one = Which::Number(i, Some(member.size));
            (Mutex::new(Some(one)), member.encrypted)
        };
        let source = Source::open(file, kind, password, &|| one.go_on())?;
        let sure = encrypted
            && source.verify(file, password, &|| match cancelled() {
                true => Err(ArchiveError::Cancelled),
                false => Ok(()),
            })?;
        let number = match &*which.lock().unwrap_or_else(|p| p.into_inner()) {
            Some(Which::Number(i, size)) => Some((*i, *size)),
            _ => None,
        };
        let make = || Collector {
            one: &one,
            // (a tar has one reader, so one taker)
            which: match number {
                Some((i, size)) => Some(Which::Number(i, size)),
                None => which.lock().unwrap_or_else(|p| p.into_inner()).take(),
            },
            open: None,
        };
        let read = || guarded(|| source.drive(file, password, &Default::default(), &make));
        let res = std::thread::scope(|s| {
            let (tx, rx) = channel();
            s.spawn(move || {
                let _ = tx.send(read());
            });
            loop {
                match rx.recv_timeout(Duration::from_millis(10)) {
                    Ok(r) => return r,
                    Err(RecvTimeoutError::Timeout) => {
                        if cancelled() {
                            one.stop.store(true, Ordering::Relaxed);
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(ArchiveError::Damaged(None));
                    }
                }
            }
        });
        // (what came after the file, in a stream, does not matter)
        if one.done.load(Ordering::Relaxed) {
            return Ok(one.got.into_inner().unwrap_or_else(|p| p.into_inner()));
        }
        match res {
            // (the password was seen to be right)
            Err(ArchiveError::PasswordWrong) if sure => {
                Err(ArchiveError::Damaged(Some(inner.to_string())))
            }
            res => res.and(Err(not_there(inner))),
        }
    })
}

struct One {
    max: u64,
    stop: AtomicBool,
    done: AtomicBool,
    got: Mutex<Vec<u8>>,
}

impl One {
    fn go_on(&self) -> Result<()> {
        match self.stop.load(Ordering::Relaxed) {
            true => Err(ArchiveError::Cancelled),
            false => Ok(()),
        }
    }
}

enum Which<'a> {
    /// The member, and its size when the archive says it.
    Number(usize, Option<u64>),
    Path {
        inner: &'a str,
        table: Box<Table>,
        making: Making,
    },
}

/// Keeps the bytes of one member.
struct Collector<'a> {
    one: &'a One,
    which: Option<Which<'a>>,
    /// What there is of it, and what there must be.
    open: Option<(Vec<u8>, Option<u64>)>,
}

impl Taker for Collector<'_> {
    fn ask(&self) -> Result<()> {
        self.one.go_on()
    }

    fn wants(&self, i: usize) -> bool {
        !self.finished() && matches!(self.which, Some(Which::Number(n, _)) if n == i)
    }

    fn begin(&mut self, i: usize, found: Option<&Found>) -> Result<bool> {
        self.ask()?;
        let (taken, size) = match (&mut self.which, found) {
            (
                Some(Which::Path {
                    inner,
                    table,
                    making,
                }),
                Some(found),
            ) => {
                let node = table.add(making, found)?;
                // (a later member never takes the name of an earlier one)
                let is_it = node.is_some() && table.find(inner) == node && table.is_file(inner);
                (is_it, Some(found.size))
            }
            (Some(Which::Number(_, size)), _) => {
                let size = *size;
                (self.wants(i), size)
            }
            _ => (false, None),
        };
        if taken {
            if size.is_some_and(|size| size > self.one.max) {
                return Err(ArchiveError::TooBig);
            }
            self.open = Some((Vec::new(), size));
        }
        Ok(taken)
    }

    fn data(&mut self, bytes: &[u8]) -> Result<()> {
        self.ask()?;
        if let Some((all, _)) = &mut self.open {
            if (all.len() + bytes.len()) as u64 > self.one.max {
                return Err(ArchiveError::TooBig);
            }
            all.extend_from_slice(bytes);
        }
        Ok(())
    }

    fn end(&mut self) -> Result<()> {
        if let Some((all, size)) = self.open.take() {
            if size.is_some_and(|size| size != all.len() as u64) {
                return Err(ArchiveError::Damaged(None));
            }
            *self.one.got.lock().unwrap_or_else(|p| p.into_inner()) = all;
            self.one.done.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    fn failed(&mut self, _: usize, e: ArchiveError) -> Result<()> {
        Err(e)
    }

    fn finished(&self) -> bool {
        self.one.done.load(Ordering::Relaxed)
    }
}
