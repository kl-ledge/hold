// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/nameindex.rs at 00303a5, adapted for Hold.

//! Every different name once: UTF-8 in one pool, name `k` is `pool[off[k]..off[k + 1]]`.

use super::ids::IdTable;

pub(super) struct Names {
    pub(super) pool: String,
    pub(super) off: Vec<u32>,
    /// Name ids by the hash of their bytes.
    lookup: IdTable,
}

impl Names {
    pub(super) fn new() -> Self {
        Names {
            pool: String::new(),
            off: vec![0],
            lookup: IdTable::new(),
        }
    }

    /// A table read from a file: `off` checked (starts at 0, ends at the pool's length, in
    /// order, on character boundaries).
    pub(super) fn from_parts(pool: String, off: Vec<u32>) -> Self {
        let mut names = Names {
            pool,
            off,
            lookup: IdTable::new(),
        };
        names.rebuild_lookup();
        names
    }

    pub(super) fn len(&self) -> usize {
        self.off.len() - 1
    }

    pub(super) fn str(&self, k: u32) -> &str {
        let (a, b) = (
            self.off[k as usize] as usize,
            self.off[k as usize + 1] as usize,
        );
        self.pool.get(a..b).unwrap_or("")
    }

    fn hash(name: &[u8]) -> u64 {
        // FNV-1a: short names, no allocation, good spread over the table's low bits once mixed
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in name {
            h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
        h ^ (h >> 29)
    }

    /// The id of `name`, added if new.
    pub(super) fn intern(&mut self, name: &str) -> u32 {
        let h = Self::hash(name.as_bytes());
        if let Some(k) = self.lookup.find(h, |k| self.str(k) == name) {
            return k;
        }
        let k = self.len() as u32;
        self.pool.push_str(name);
        self.off.push(self.pool.len() as u32);
        let (pool, off) = (&self.pool, &self.off);
        self.lookup.insert(h, k, |j| {
            Self::hash(&pool.as_bytes()[off[j as usize] as usize..off[j as usize + 1] as usize])
        });
        k
    }

    fn rebuild_lookup(&mut self) {
        let mut t = IdTable::new();
        t.grow(self.len(), &|j| Self::hash(self.str(j).as_bytes()));
        for k in 0..self.len() as u32 {
            let name = self.str(k);
            let h = Self::hash(name.as_bytes());
            // the same name stored twice: the first one serves
            if t.find(h, |j| self.str(j) == name).is_none() {
                t.insert(h, k, |j| Self::hash(self.str(j).as_bytes()));
            }
        }
        self.lookup = t;
    }

    pub(super) fn memory(&self) -> usize {
        self.pool.capacity() + self.off.capacity() * 4 + self.lookup.memory()
    }

    pub(super) fn shrink(&mut self) {
        self.pool.shrink_to_fit();
        self.off.shrink_to_fit();
    }
}
