//! A file's content against the rule: read by blocks of [`BLOCK`], each fed to a
//! [`ContentMatcher`]; the time spent matching is looked at before each block and after it,
//! and past [`SLOW_REGEX`] the file is given up.

use std::cell::RefCell;
use std::io::{self, Read};
use std::path::Path;
use std::time::Duration;

use hold_core::search::ContentMatcher;

use super::{BLOCK, FindSkip, FindSource, SLOW_REGEX};

/// What the content of one file gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    /// The rule is in it.
    Found,
    /// Read to its end: the rule is not in it.
    Absent,
    /// The rule took more than [`SLOW_REGEX`] on it.
    Slow,
    /// Not read, or not to its end.
    Skipped(FindSkip),
    /// The search was stopped.
    Cancelled,
}

thread_local! {
    /// The block of each thread, kept from one file to the next.
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Searches the rule of `rule` (compiled once for the whole search) in `file`, read through
/// `source`; `stopped` is asked before each block.
pub(super) fn search(
    source: &dyn FindSource,
    file: &Path,
    rule: &ContentMatcher,
    stopped: &dyn Fn() -> bool,
) -> Outcome {
    let mut matcher = rule.fresh();
    let mut reader = match source.open_read(file) {
        Ok(r) => r,
        Err(skip) => return Outcome::Skipped(skip),
    };
    BUFFER.with_borrow_mut(|buf| {
        buf.resize(BLOCK, 0);
        let mut spent = Duration::ZERO;
        loop {
            if stopped() {
                return Outcome::Cancelled;
            }
            if spent > SLOW_REGEX {
                return Outcome::Slow;
            }
            let n = match fill(&mut *reader, buf) {
                Ok(n) => n,
                Err(e) => return Outcome::Skipped(skip_of(&e)),
            };
            // (a short block is the last: the end of the file decides a match reaching it)
            let last = n < buf.len();
            let before = source.now();
            let found = matcher.feed(&buf[..n]) || (last && matcher.finish());
            spent += source.now().saturating_duration_since(before);
            if found {
                return Outcome::Found;
            }
            if spent > SLOW_REGEX {
                return Outcome::Slow;
            }
            if last {
                return Outcome::Absent;
            }
        }
    })
}

/// Reads into `buf` until it is full or the file ends; how many bytes came.
fn fill(reader: &mut dyn Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut at = 0;
    while at < buf.len() {
        match reader.read(&mut buf[at..]) {
            Ok(0) => break,
            Ok(n) => at += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(at)
}

/// Why a read failed once the file was open: refused, gone, or else a part of it locked by
/// another program.
fn skip_of(e: &io::Error) -> FindSkip {
    match e.kind() {
        io::ErrorKind::PermissionDenied => FindSkip::Refused,
        io::ErrorKind::NotFound => FindSkip::Gone,
        _ => FindSkip::Locked,
    }
}
