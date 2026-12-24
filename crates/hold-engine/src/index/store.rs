// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/nameindex.rs at 00303a5, adapted for Hold.

//! The index file, one per root: a cache, so a damaged, older or foreign file is refused
//! (`InvalidData`) and the root walked again; nothing in it can make Hold panic.
//!
//! Layout, little-endian: the magic, the version, the root, the counts and the journal, then
//! the arrays (parents, name ids, flags, name offsets, the name pool, the folders' file ids
//! and their nodes), then an FNV-1a sum of everything before it. Version 2 has two bytes of
//! flags a node (the attributes of the colour rules); a version 1 file is refused, so its
//! root is walked again.
//!
//! Beside it, a position file holds the change journal position between two whole saves:
//! the sum of the index file it belongs to, the journal's id and next record, its own sum.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::ids::IdTable;
use super::names::Names;
use super::{Index, NONE, REMOVED, fold_path};

const MAGIC: &[u8; 8] = b"HOLDIDX\0";
const VERSION: u32 = 2;
const POS_MAGIC: &[u8; 8] = b"HOLDPOS\0";
const POS_LEN: usize = 40;
/// A root longer than this is not a root.
const ROOT_MAX: usize = 32 * 1024;
const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(h, |h, &b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "not an index file of this root")
}

/// A writer that sums what goes through it.
struct Summed<W> {
    inner: W,
    sum: u64,
}

impl<W: Write> Write for Summed<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.sum = fnv(self.sum, &buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// A reader that sums what comes through it.
struct Summing<R> {
    inner: R,
    sum: u64,
}

impl<R: Read> Read for Summing<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.sum = fnv(self.sum, &buf[..n]);
        Ok(n)
    }
}

fn write_u32s(w: &mut impl Write, v: &[u32]) -> io::Result<()> {
    for part in v.chunks(16 * 1024) {
        let bytes: Vec<u8> = part.iter().flat_map(|x| x.to_le_bytes()).collect();
        w.write_all(&bytes)?;
    }
    Ok(())
}

fn write_u16s(w: &mut impl Write, v: &[u16]) -> io::Result<()> {
    for part in v.chunks(32 * 1024) {
        let bytes: Vec<u8> = part.iter().flat_map(|x| x.to_le_bytes()).collect();
        w.write_all(&bytes)?;
    }
    Ok(())
}

fn write_u64s(w: &mut impl Write, v: &[u64]) -> io::Result<()> {
    for part in v.chunks(8 * 1024) {
        let bytes: Vec<u8> = part.iter().flat_map(|x| x.to_le_bytes()).collect();
        w.write_all(&bytes)?;
    }
    Ok(())
}

fn read_u32(r: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64(r: &mut impl Read) -> io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn read_u16s(r: &mut impl Read, n: usize) -> io::Result<Vec<u16>> {
    let mut out = Vec::with_capacity(n);
    let mut buf = vec![0u8; 64 * 1024];
    let mut left = n * 2;
    while left > 0 {
        let take = left.min(buf.len());
        r.read_exact(&mut buf[..take])?;
        out.extend(
            buf[..take]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c)),
        );
        left -= take;
    }
    Ok(out)
}

fn read_u32s(r: &mut impl Read, n: usize) -> io::Result<Vec<u32>> {
    let mut out = Vec::with_capacity(n);
    let mut buf = vec![0u8; 64 * 1024];
    let mut left = n * 4;
    while left > 0 {
        let take = left.min(buf.len());
        r.read_exact(&mut buf[..take])?;
        out.extend(
            buf[..take]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| u32::from_le_bytes(*c)),
        );
        left -= take;
    }
    Ok(out)
}

fn read_u64s(r: &mut impl Read, n: usize) -> io::Result<Vec<u64>> {
    let mut out = Vec::with_capacity(n);
    let mut b = [0u8; 8];
    for _ in 0..n {
        r.read_exact(&mut b)?;
        out.push(u64::from_le_bytes(b));
    }
    Ok(out)
}

/// The header: everything before the arrays.
struct Header {
    root: PathBuf,
    n: usize,
    k: usize,
    pool: usize,
    frns: usize,
    journal: Option<(u64, i64)>,
}

fn read_header(r: &mut impl Read) -> io::Result<Header> {
    let mut magic = [0u8; 8];
    r.read_exact(&mut magic)?;
    if &magic != MAGIC || read_u32(r)? != VERSION {
        return Err(bad());
    }
    let rl = read_u32(r)? as usize;
    if rl > ROOT_MAX {
        return Err(bad());
    }
    let mut root = vec![0u8; rl];
    r.read_exact(&mut root)?;
    let root = PathBuf::from(String::from_utf8(root).map_err(|_| bad())?);
    let mut c = [0u64; 4];
    for x in &mut c {
        *x = read_u64(r)?;
    }
    let (jid, jnext) = (read_u64(r)?, read_u64(r)? as i64);
    let size = |x: u64| usize::try_from(x).map_err(|_| bad());
    Ok(Header {
        root,
        n: size(c[0])?,
        k: size(c[1])?,
        pool: size(c[2])?,
        frns: size(c[3])?,
        journal: (jnext >= 0).then_some((jid, jnext)),
    })
}

/// Whether there are no loops among the parents (each node reaches the root).
fn reaches_root(parent: &[u32]) -> bool {
    // 0: not seen, 1: on the current climb, 2: reaches the root
    let mut state = vec![0u8; parent.len()];
    state[0] = 2;
    let mut climb = Vec::new();
    for i in 1..parent.len() {
        let mut j = i;
        while state[j] == 0 {
            state[j] = 1;
            climb.push(j);
            let p = parent[j];
            if p == NONE {
                return false;
            }
            j = p as usize;
        }
        if state[j] == 1 {
            return false;
        }
        for c in climb.drain(..) {
            state[c] = 2;
        }
    }
    true
}

impl Index {
    /// The position file beside the index file `file`.
    pub fn position_file(file: &Path) -> PathBuf {
        file.with_extension("pos")
    }

    /// Writes the whole index to `file` (through a temporary file renamed over it).
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let tmp = file.with_extension("tmp");
        {
            let mut f = Summed {
                inner: BufWriter::with_capacity(1 << 20, File::create(&tmp)?),
                sum: FNV_START,
            };
            f.write_all(MAGIC)?;
            f.write_all(&VERSION.to_le_bytes())?;
            let root = self.root.to_string_lossy();
            f.write_all(&(root.len() as u32).to_le_bytes())?;
            f.write_all(root.as_bytes())?;
            let (jid, jnext) = self.journal.unwrap_or((0, -1));
            for v in [
                self.parent.len() as u64,
                self.names.len() as u64,
                self.names.pool.len() as u64,
                self.frn.len() as u64,
                jid,
                jnext as u64,
            ] {
                f.write_all(&v.to_le_bytes())?;
            }
            write_u32s(&mut f, &self.parent)?;
            write_u32s(&mut f, &self.name_id)?;
            write_u16s(&mut f, &self.flags)?;
            write_u32s(&mut f, &self.names.off)?;
            f.write_all(self.names.pool.as_bytes())?;
            let (frns, nodes): (Vec<u64>, Vec<u32>) =
                self.frn.iter().map(|(&k, &v)| (k, v)).unzip();
            write_u64s(&mut f, &frns)?;
            write_u32s(&mut f, &nodes)?;
            let sum = f.sum;
            let mut inner = f.inner;
            inner.write_all(&sum.to_le_bytes())?;
            inner.flush()?;
        }
        // the position file belongs to the file being replaced: gone before the new one lands
        let _ = std::fs::remove_file(Self::position_file(file));
        std::fs::rename(&tmp, file)
    }

    /// Writes only the change journal position, beside `file`, when `file` was saved from this
    /// index with no change since. `Ok(false)` when it was not (then save it whole). An index
    /// with no journal has no position to move: a matching file is left as it is.
    pub fn save_position(&self, file: &Path) -> io::Result<bool> {
        let mut f = File::open(file)?;
        let h = match read_header(&mut BufReader::new(&mut f)) {
            Ok(h) => h,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => return Ok(false),
            Err(e) => return Err(e),
        };
        if h.n != self.parent.len()
            || h.k != self.names.len()
            || h.pool != self.names.pool.len()
            || h.frns != self.frn.len()
            || fold_path(&h.root) != fold_path(&self.root)
        {
            return Ok(false);
        }
        let Some((jid, jnext)) = self.journal else {
            return Ok(true);
        };
        if h.journal.is_some_and(|(id, _)| id != jid) {
            return Ok(false);
        }
        f.seek(SeekFrom::End(-8))?;
        let file_sum = read_u64(&mut f)?;
        drop(f);
        let mut b = Vec::with_capacity(POS_LEN);
        b.extend_from_slice(POS_MAGIC);
        b.extend_from_slice(&file_sum.to_le_bytes());
        b.extend_from_slice(&jid.to_le_bytes());
        b.extend_from_slice(&jnext.to_le_bytes());
        b.extend_from_slice(&fnv(FNV_START, &b).to_le_bytes());
        let pos = Self::position_file(file);
        let tmp = pos.with_extension("pos.tmp");
        std::fs::write(&tmp, &b)?;
        std::fs::rename(&tmp, &pos)?;
        Ok(true)
    }

    /// Reads the index file `file` of `root`: refused (`InvalidData`) when it is torn,
    /// damaged, of another version or of another root.
    pub fn load(file: &Path, root: &Path) -> io::Result<Index> {
        let f = File::open(file)?;
        let size = f.metadata()?.len();
        let mut r = Summing {
            inner: BufReader::with_capacity(1 << 20, f),
            sum: FNV_START,
        };
        let h = read_header(&mut r)?;
        if fold_path(&h.root) != fold_path(root) {
            return Err(bad());
        }
        let (n, k, pl, nf) = (h.n, h.k, h.pool, h.frns);
        // the sizes must fit the file before anything that big is allocated
        let need = (n as u128) * 10 + (k as u128 + 1) * 4 + pl as u128 + (nf as u128) * 12;
        if n == 0 || nf > n || need > size as u128 {
            return Err(bad());
        }
        let parent = read_u32s(&mut r, n)?;
        let name_id = read_u32s(&mut r, n)?;
        let flags = read_u16s(&mut r, n)?;
        let off = read_u32s(&mut r, k + 1)?;
        let mut pool = vec![0u8; pl];
        r.read_exact(&mut pool)?;
        let frns = read_u64s(&mut r, nf)?;
        let nodes = read_u32s(&mut r, nf)?;
        let sum = r.sum;
        let mut inner = r.inner;
        if read_u64(&mut inner)? != sum {
            return Err(bad());
        }
        let pool = String::from_utf8(pool).map_err(|_| bad())?;
        if off[0] != 0
            || off[k] as usize != pl
            || off.windows(2).any(|w| w[0] > w[1])
            || off.iter().any(|&o| !pool.is_char_boundary(o as usize))
            || parent[0] != NONE
            || (1..n).any(|i| parent[i] as usize >= n)
            || name_id.iter().any(|&x| x as usize >= k)
            || nodes.iter().any(|&v| v as usize >= n)
            || !reaches_root(&parent)
        {
            return Err(bad());
        }
        let removed = flags.iter().filter(|&&f| f & REMOVED != 0).count();
        let mut ix = Index {
            root: root.to_path_buf(),
            parent,
            name_id,
            flags,
            names: Names::from_parts(pool, off),
            dirs: IdTable::new(),
            removed,
            frn: frns.into_iter().zip(nodes).collect(),
            journal: h.journal,
            generation: 0,
        };
        ix.index_dirs();
        if let Some(p) = Self::read_position(file, sum, ix.journal) {
            ix.journal = Some(p);
        }
        Ok(ix)
    }

    /// The position the position file beside `file` holds, when it belongs to the file whose
    /// sum is `file_sum` and to the same journal.
    fn read_position(
        file: &Path,
        file_sum: u64,
        journal: Option<(u64, i64)>,
    ) -> Option<(u64, i64)> {
        let b = std::fs::read(Self::position_file(file)).ok()?;
        if b.len() != POS_LEN || &b[..8] != POS_MAGIC {
            return None;
        }
        let u = |i: usize| {
            let mut x = [0u8; 8];
            x.copy_from_slice(&b[i..i + 8]);
            u64::from_le_bytes(x)
        };
        if u(32) != fnv(FNV_START, &b[..32]) || u(8) != file_sum {
            return None;
        }
        let (jid, jnext) = (u(16), u(24) as i64);
        if journal.is_some_and(|(id, _)| id != jid) || jnext < 0 {
            return None;
        }
        Some((jid, jnext))
    }
}
