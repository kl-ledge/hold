// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/parwrite.rs at 00303a5, adapted for Hold.

//! Writes small extracted files on a pool of threads. For archives of many small files the
//! cost is creating, closing (antivirus scans each file on close) and stamping every file, not
//! decoding: a tar of 20 000 small files took 43 s written one by one, Windows' tar 20 s.
//! The archive stream is still read in order by one thread; it hands each small file's bytes
//! here (bounded by a byte budget) and keeps going.

use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Condvar, Mutex, MutexGuard};

/// Files up to this size go to the pool (bigger ones are streamed by the caller).
pub(crate) const SMALL: u64 = 4 << 20;
/// Writer threads: they mostly wait in the kernel (create / close and the antivirus scan on
/// close), so more than the cores pays off: 20 000 small files, 8 threads 26.5 s, 16 21.6 s,
/// 32 16.7 s (Windows' tar 21.7 s).
pub(crate) fn threads() -> usize {
    std::thread::available_parallelism()
        .map_or(8, |n| n.get() * 2)
        .clamp(4, 32)
}

/// Bytes waiting in the queue at most.
const BUDGET: u64 = 64 << 20;

/// The way to the writers.
pub(crate) struct Pool<'a> {
    tx: SyncSender<(usize, Vec<u8>)>,
    queue: &'a Queue,
}

#[derive(Default)]
struct Queue {
    bytes: Mutex<u64>,
    room: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, u64> {
        self.bytes.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Pool<'_> {
    /// Runs `read` with a pool of `threads` that calls `write` for each file it is given, and waits
    /// for the last one. `write` must not panic, and must come back quickly once all is to stop:
    /// every file of the queue still goes through it.
    pub(crate) fn run<R>(
        threads: usize,
        write: &(dyn Fn(usize, Vec<u8>) + Sync),
        read: impl FnOnce(&Pool) -> R,
    ) -> R {
        let (tx, rx) = sync_channel(1024);
        let (rx, queue) = (Mutex::new(rx), Queue::default());
        std::thread::scope(|s| {
            // (dropped when `read` returns or panics: the writers then end)
            let pool = Pool { tx, queue: &queue };
            for _ in 0..threads.max(1) {
                s.spawn(|| {
                    loop {
                        let next = rx.lock().unwrap_or_else(|p| p.into_inner()).recv();
                        let Ok((i, data)): Result<(usize, Vec<u8>), _> = next else {
                            return;
                        };
                        let n = data.len() as u64;
                        write(i, data);
                        *queue.lock() -= n;
                        queue.room.notify_all();
                    }
                });
            }
            read(&pool)
        })
    }

    /// Queues a file; waits while the queue holds more than the byte budget.
    pub(crate) fn submit(&self, i: usize, data: Vec<u8>) {
        let n = data.len() as u64;
        {
            let mut bytes = self.queue.lock();
            while *bytes > 0 && *bytes + n > BUDGET {
                bytes = self
                    .queue
                    .room
                    .wait(bytes)
                    .unwrap_or_else(|p| p.into_inner());
            }
            *bytes += n;
        }
        // (the receiver outlives the pool)
        let _ = self.tx.send((i, data));
    }
}

#[cfg(test)]
#[path = "parwrite_tests.rs"]
mod tests;
