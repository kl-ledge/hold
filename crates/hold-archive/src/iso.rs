// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/iso.rs at 00303a5, adapted for Hold.

//! ISO 9660 disc images (read-only) through `hadris-iso`: Rock Ridge, Joliet (long Unicode
//! names), the ISO 9660:1999 tree and plain ISO 9660 are all understood; the most capable tree
//! of an image is shown (Rock Ridge > Joliet > primary). Version suffixes (`;1`) are hidden by
//! the reader. Multi-extent files are supported by the reader.
//!
//! UDF (1.02 - 2.01, `hadris-udf`) is tried first, so UDF-only images and the UDF half of
//! "bridge" discs (Windows installers, DVDs) show their real content; images without UDF fall
//! back to ISO 9660. Not covered: UDF 2.50+ metadata partitions / virtual partitions
//! (Blu-ray, multi-session rewritable media).

use std::path::Path;
use std::time::SystemTime;

use hadris_fs::sync::FileSystem;
use hadris_fs::{DirCursor, FileType, MountOptions, NodeId, OpenMode};
use hadris_io::StdIo;
use hadris_iso::sync::IsoFs;
use hadris_storage::BlockSize;
use hadris_storage::ReadOnly;
use hadris_storage::sync::StreamDevice;
use hadris_udf::sync::UdfFs;

use crate::drive::{Taker, pour};
use crate::error::{ArchiveError, At, Result};
use crate::list::{Found, What};
use crate::table::MAX_NAMES;
use crate::volume::{ReadSeek, open_source};

const MAX_DEPTH: usize = 64;
const MAX_ENTRIES: usize = 2_000_000;

type Device = StreamDevice<ReadOnly<StdIo<Box<dyn ReadSeek>>>>;

struct Node {
    path: String,
    id: NodeId,
    what: What,
    size: u64,
    mtime: Option<SystemTime>,
}

/// The image reader's error: the system's own when the file could not be read.
fn device_error(e: impl Into<std::io::Error>) -> ArchiveError {
    e.into().into()
}

fn device(path: &Path) -> Result<Device> {
    let src = open_source(path).at(path)?;
    StreamDevice::new(
        ReadOnly::new(StdIo::new(src)),
        BlockSize::new(2048).unwrap(),
    )
    .map_err(device_error)
}

fn open_iso(path: &Path) -> Result<IsoFs<Device>> {
    IsoFs::mount(device(path)?, MountOptions::new()).map_err(device_error)
}

fn open_udf(path: &Path) -> Result<UdfFs<Device>> {
    UdfFs::mount(device(path)?, MountOptions::new()).map_err(device_error)
}

/// Walks the whole tree (depth-first, directories before their children); special files are left
/// out. `go_on` is asked for each item.
fn walk<F: FileSystem>(fs: &mut F, go_on: &dyn Fn() -> Result<()>) -> Result<Vec<Node>> {
    let mut out = Vec::new();
    let mut names = 0;
    // the folders from the root to the one being read
    let mut way: Vec<NodeId> = Vec::new();
    let mut stack: Vec<(NodeId, String, usize)> = vec![(fs.root(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = stack.pop() {
        if depth >= MAX_DEPTH {
            return Err(ArchiveError::Damaged(None));
        }
        way.truncate(depth);
        if way.contains(&dir) {
            return Err(ArchiveError::Damaged(Some(prefix)));
        }
        way.push(dir);
        let mut children = Vec::new();
        let mut cursor = DirCursor::START;
        while let Some(e) = fs.readdir(dir, cursor).map_err(device_error)? {
            go_on()?;
            cursor = e.next_cursor();
            let name = String::from_utf8_lossy(e.name().as_bytes()).into_owned();
            if name == "." || name == ".." || name.is_empty() {
                continue;
            }
            let meta = e.metadata();
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let mtime = meta
                .modified()
                .and_then(|d| crate::timeconv::from_unix(d.unix_seconds()));
            let (what, size) = match meta.file_type() {
                FileType::Dir => (What::Folder, 0),
                FileType::File => (What::File, meta.len()),
                FileType::Symlink => (What::Link, 0),
                _ => continue,
            };
            children.push(Node {
                path,
                id: e.node(),
                what,
                size,
                mtime,
            });
            // (folders that share what is in them multiply it: a small image can name terabytes)
            names += children.last().map_or(0, |n: &Node| n.path.len());
            if out.len() + children.len() > MAX_ENTRIES || names > MAX_NAMES {
                return Err(ArchiveError::TooBig);
            }
        }
        // Emit in directory order; descend afterwards (stack keeps listing order).
        let mut dirs = Vec::new();
        for c in children {
            if c.what == What::Folder {
                dirs.push((c.id, c.path.clone(), depth + 1));
            }
            out.push(c);
        }
        stack.extend(dirs.into_iter().rev());
    }
    Ok(out)
}

fn found(n: &Node) -> Found {
    Found {
        name: n.path.clone(),
        what: n.what,
        size: n.size,
        packed: 0,
        modified: n.mtime,
        encrypted: false,
        checked: false,
    }
}

pub(crate) fn list(
    path: &Path,
    go_on: &dyn Fn() -> Result<()>,
    each: &mut dyn FnMut(Found) -> Result<()>,
) -> Result<()> {
    let nodes = match open_udf(path) {
        Ok(mut udf) => walk(&mut udf, go_on)?,
        Err(_) => walk(&mut open_iso(path)?, go_on)?,
    };
    nodes.iter().try_for_each(|n| each(found(n)))
}

/// Adapts an open ISO node to `std::io::Read`.
struct NodeReader<'a, F: FileSystem> {
    fs: &'a mut F,
    node: NodeId,
    off: u64,
    size: u64,
}

impl<F: FileSystem> std::io::Read for NodeReader<'_, F> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.off >= self.size {
            return Ok(0);
        }
        let n = self
            .fs
            .read(self.node, self.off, buf)
            .map_err(Into::<std::io::Error>::into)?;
        self.off += n as u64;
        Ok(n)
    }
}

/// Hands the files over one by one.
pub(crate) fn drive<T: Taker>(path: &Path, t: &mut T) -> Result<()> {
    match open_udf(path) {
        Ok(mut udf) => drive_fs(&mut udf, t),
        Err(_) => drive_fs(&mut open_iso(path)?, t),
    }
}

fn drive_fs<F: FileSystem, T: Taker>(fs: &mut F, t: &mut T) -> Result<()> {
    let nodes = walk(fs, &|| t.ask())?;
    for (i, n) in nodes.iter().enumerate() {
        if !t.begin(i, Some(&found(n)))? {
            continue;
        }
        if let Err(e) = fs.open(n.id, OpenMode::Read) {
            t.failed(i, device_error(e).in_member(&n.path))?;
            continue;
        }
        let mut reader = NodeReader {
            fs: &mut *fs,
            node: n.id,
            off: 0,
            size: n.size,
        };
        let res = pour(t, i, &n.path, &mut reader);
        let _ = fs.close(n.id);
        res?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "iso_tests.rs"]
mod tests;
