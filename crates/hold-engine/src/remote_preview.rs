//! The quick view and the viewer on a server (SFTP, FTP, S3; SMB goes through Windows): « Ctrl Q,
//! F3 lisent au plus 2 Mo d'un texte et 16 Mo d'une image distante ; au-delà, la fiche. »
//!
//! What is read stays in memory and goes with the preview: nothing of it is written on the
//! disk, so nothing is left to sweep. A PDF, a video, a sound or any other file shows its details
//! only (the fiche): showing them would mean receiving the whole file. A folder too: counting
//! what it holds would list it on the server at each move of the cursor.

use std::io::{self, Write};
use std::sync::Arc;

use hold_core::messages;
use hold_core::preview::{Kind, REMOTE_IMAGE_MAX, TEXT_MAX, decode_as, image_size, kind_of};
use hold_core::remote::RemoteLocation;
use hold_core::state::{Content, PreviewJob};

use crate::preview::{Loaded, MediaFile, PreviewSource};
use crate::remote::{RemoteDirs, RemoteError, Session};

/// The previews of `inner`, those of the servers' files read through their sessions.
pub struct RemotePreview {
    inner: Arc<dyn PreviewSource>,
    dirs: Arc<RemoteDirs>,
}

impl RemotePreview {
    /// The previews of `inner`, a server's files read through the sessions of `dirs`.
    pub fn new(inner: Arc<dyn PreviewSource>, dirs: Arc<RemoteDirs>) -> Self {
        Self { inner, dirs }
    }
}

impl PreviewSource for RemotePreview {
    fn load(&self, job: &PreviewJob, cancelled: &(dyn Fn() -> bool + Sync)) -> Loaded {
        let Some(at) = RemoteLocation::from_path(&job.path) else {
            return self.inner.load(job, cancelled);
        };
        if job.entry.is_dir() {
            return Loaded::info(None);
        }
        let read = match self.dirs.session(at.connection) {
            Some(session) => preview(&*session, &at.path, job, cancelled),
            None => Err(RemoteError::Lost),
        };
        read.unwrap_or_else(|e| match e {
            RemoteError::Cancelled => Loaded::info(None),
            e => Loaded::failed(messages::read_failed(false, &e.message())),
        })
    }

    fn page(&self, doc: &Loaded, page: u32, width: u32) -> Option<Vec<u8>> {
        self.inner.page(doc, page, width)
    }

    fn chunk(&self, file: &MediaFile, start: u64, len: u64) -> Option<Vec<u8>> {
        self.inner.chunk(file, start, len)
    }
}

/// What the preview shows of the file `path` of `session`, `job.entry.size` bytes as listed.
fn preview(
    session: &dyn Session,
    path: &str,
    job: &PreviewJob,
    cancelled: &dyn Fn() -> bool,
) -> Result<Loaded, RemoteError> {
    let size = job.entry.size;
    let mut head = Vec::new();
    read_up_to(session, path, &mut head, TEXT_MAX, cancelled)?;
    // (the file may have changed since it was listed: what was read tells more)
    let size = size.max(head.len() as u64);
    let cut = |bytes: &[u8]| (bytes.len() as u64) < size;
    match kind_of(&job.entry.name, size, &head) {
        Kind::Text => Ok(Loaded {
            text: Some(decode_as(&head, job.encoding).text.into()),
            ..Loaded::new(Content::Text {
                note: hold_core::preview::truncated_line(head.len() as u64, size),
            })
        }),
        Kind::Image(mime) if size <= REMOTE_IMAGE_MAX.min(job.limit) => {
            if cut(&head) {
                read_up_to(session, path, &mut head, REMOTE_IMAGE_MAX, cancelled)?;
            }
            if cut(&head) {
                // (it grew past the limit since it was listed)
                return Ok(Loaded::info(None));
            }
            let pixels = image_size(&head);
            let mut loaded = Loaded {
                bytes: Some((mime, head.into())),
                ..Loaded::new(Content::Image {
                    width: pixels.map(|s| s.0),
                    height: pixels.map(|s| s.1),
                })
            };
            if let Some((width, height)) = pixels {
                loaded.facts.push(messages::dimensions_fact(width, height));
            }
            Ok(loaded)
        }
        _ => Ok(Loaded::info(None)),
    }
}

/// Reads `path` into `bytes`, from where they end, until it holds `max` bytes or the file ends.
fn read_up_to(
    session: &dyn Session,
    path: &str,
    bytes: &mut Vec<u8>,
    max: u64,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), RemoteError> {
    let from = bytes.len() as u64;
    let mut out = Capped {
        bytes,
        max: usize::try_from(max).unwrap_or(usize::MAX),
    };
    match session.read(path, from, &mut out, cancelled) {
        Ok(_) => Ok(()),
        // (stopped here on purpose: the rest is not shown)
        Err(_) if out.full() => Ok(()),
        Err(e) => Err(e),
    }
}

/// Takes bytes until it holds `max`, then refuses more: the reading stops there.
struct Capped<'a> {
    bytes: &'a mut Vec<u8>,
    max: usize,
}

impl Capped<'_> {
    fn full(&self) -> bool {
        self.bytes.len() >= self.max
    }
}

impl Write for Capped<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let room = self.max - self.bytes.len().min(self.max);
        if room == 0 {
            return Err(io::Error::other("enough for the preview"));
        }
        let n = buf.len().min(room);
        self.bytes.extend_from_slice(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "remote_preview_tests.rs"]
mod tests;
