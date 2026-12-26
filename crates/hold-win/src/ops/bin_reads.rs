//! What a drive's Recycle Bin holds, read once for all the checks of a Recycle.
//!
//! WHY: an agent's Recycle reads what this user's bin holds at the request, again at its turn,
//! and again before the renames ([`fastrecycle`](super::fastrecycle)). Each read lists every `$I`
//! record and asks Windows (`SHQueryRecycleBinW`): 1.7 to 2.1 s for about 10,400 items at rest, up
//! to 47.6 s on a busy machine. A full bin is common for someone who never empties it.
//!
//! A read is kept, in memory only, for as long as the bin's folder (`X:\$Recycle.Bin\<SID>`, so
//! one for each drive and each user) keeps its last-write time: NTFS changes it whenever an entry
//! comes in, goes out or is renamed there, whoever does it (Hold, File Explorer, « Vider la
//! corbeille »). Hold also forgets every read after its own changes to the bin
//! ([`forget`](Reads::forget), from `notify_bin`).
//!
//! A read is kept only when nothing can have slipped past that time:
//! - the time is the same before and after the read (a change during it is not missed);
//! - the time is older than [`RACY`] when the read starts, so a change in the same tick of the
//!   clock as the one before cannot leave the same time;
//! - the drive is a fixed NTFS one (the caller says so), and the time can be read.
//!
//! Otherwise each check reads, as before. A read that gives nothing is not kept.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

/// How old the bin folder's time must be, when a read starts, for that read to be kept.
pub(crate) const RACY: Duration = Duration::from_secs(1);

/// The two counts of what a bin holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum What {
    /// The sizes the `$I` records give.
    Records,
    /// Windows' own count (`SHQueryRecycleBinW`).
    Windows,
}

/// A kept read.
struct Kept {
    bin: PathBuf,
    what: What,
    time: SystemTime,
    bytes: u64,
}

/// The kept reads.
pub(crate) struct Reads {
    kept: Mutex<Vec<Kept>>,
    racy: Duration,
    /// How many reads were really made (for the tests and the measures).
    made: AtomicU32,
}

/// Hold's kept reads.
pub(crate) static READS: Reads = Reads::new(RACY);

/// The last-write time of the folder `bin`, links not followed.
fn time_of(bin: &Path) -> Option<SystemTime> {
    std::fs::symlink_metadata(bin)
        .and_then(|m| m.modified())
        .ok()
}

impl Reads {
    pub(crate) const fn new(racy: Duration) -> Self {
        Reads {
            kept: Mutex::new(Vec::new()),
            racy,
            made: AtomicU32::new(0),
        }
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Vec<Kept>> {
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `what` of the bin folder `bin`: the kept read when the folder's time has not changed since,
    /// otherwise `read`'s, kept when it may be (see the module notes). `sure`: the drive is a fixed
    /// NTFS one; when not, `read` is always asked.
    pub(crate) fn read(
        &self,
        bin: &Path,
        what: What,
        sure: bool,
        read: impl FnOnce() -> Option<u64>,
    ) -> Option<u64> {
        let read = || {
            self.made.fetch_add(1, Ordering::Relaxed);
            read()
        };
        if !sure {
            return read();
        }
        let Some(before) = time_of(bin) else {
            return read();
        };
        let same = |k: &Kept| k.bin == bin && k.what == what;
        if let Some(k) = self.kept().iter().find(|k| same(k))
            && k.time == before
        {
            return Some(k.bytes);
        }
        let started = SystemTime::now();
        let bytes = read()?;
        let old = started
            .duration_since(before)
            .is_ok_and(|age| age >= self.racy);
        let mut kept = self.kept();
        kept.retain(|k| !same(k));
        if old && time_of(bin) == Some(before) {
            kept.push(Kept {
                bin: bin.to_path_buf(),
                what,
                time: before,
                bytes,
            });
        }
        Some(bytes)
    }

    /// How many reads were really made so far.
    #[cfg(test)]
    pub(crate) fn made(&self) -> u32 {
        self.made.load(Ordering::Relaxed)
    }

    /// Forgets every kept read: after Hold changed a bin.
    pub(crate) fn forget(&self) {
        self.kept().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A fake `$Recycle.Bin` of the test's own, under a `hold-*` folder of the temp folder,
    /// removed when dropped (even when the test fails).
    struct FakeBins(PathBuf);

    impl FakeBins {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("hold-binreads-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("$Recycle.Bin")).unwrap();
            FakeBins(root)
        }

        /// The fake bin folder of the user `sid`, made.
        fn user(&self, sid: &str) -> PathBuf {
            let bin = self.0.join("$Recycle.Bin").join(sid);
            std::fs::create_dir_all(&bin).unwrap();
            bin
        }
    }

    impl Drop for FakeBins {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A read that counts how often it is asked and gives `bytes`.
    fn counted(n: &Cell<u32>, bytes: Option<u64>) -> impl FnOnce() -> Option<u64> + '_ {
        move || {
            n.set(n.get() + 1);
            bytes
        }
    }

    /// Changes the folder's time as an entry coming in does, and checks that it did.
    fn add_entry(bin: &Path, name: &str) {
        let before = time_of(bin);
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(bin.join(name), b"x").unwrap();
        assert_ne!(
            time_of(bin),
            before,
            "an entry that comes in changes the time"
        );
    }

    #[test]
    fn two_checks_in_a_row_read_once() {
        let bins = FakeBins::new("twice");
        let bin = bins.user("S-1-5-21-1");
        let reads = Reads::new(Duration::ZERO);
        let n = Cell::new(0);
        assert_eq!(
            reads.read(&bin, What::Records, true, counted(&n, Some(7))),
            Some(7)
        );
        assert_eq!(
            reads.read(&bin, What::Records, true, counted(&n, Some(9))),
            Some(7)
        );
        assert_eq!(n.get(), 1, "the second check takes the kept read");
    }

    #[test]
    fn a_changed_time_reads_again() {
        let bins = FakeBins::new("changed");
        let bin = bins.user("S-1-5-21-1");
        let reads = Reads::new(Duration::ZERO);
        let n = Cell::new(0);
        reads.read(&bin, What::Records, true, counted(&n, Some(7)));
        add_entry(&bin, "$Iabc.txt");
        assert_eq!(
            reads.read(&bin, What::Records, true, counted(&n, Some(9))),
            Some(9)
        );
        // an entry that goes out, too
        let before = time_of(&bin);
        std::thread::sleep(Duration::from_millis(30));
        std::fs::remove_file(bin.join("$Iabc.txt")).unwrap();
        assert_ne!(
            time_of(&bin),
            before,
            "an entry that goes out changes the time"
        );
        assert_eq!(
            reads.read(&bin, What::Records, true, counted(&n, Some(5))),
            Some(5)
        );
        assert_eq!(n.get(), 3);
    }

    #[test]
    fn without_a_readable_time_each_check_reads() {
        let bins = FakeBins::new("notime");
        let bin = bins.0.join("$Recycle.Bin").join("S-1-5-21-none");
        let reads = Reads::new(Duration::ZERO);
        let n = Cell::new(0);
        reads.read(&bin, What::Records, true, counted(&n, Some(7)));
        reads.read(&bin, What::Records, true, counted(&n, Some(7)));
        assert_eq!(n.get(), 2);
    }

    #[test]
    fn a_drive_that_is_not_fixed_ntfs_reads_each_time() {
        let bins = FakeBins::new("notsure");
        let bin = bins.user("S-1-5-21-1");
        let reads = Reads::new(Duration::ZERO);
        let n = Cell::new(0);
        reads.read(&bin, What::Records, false, counted(&n, Some(7)));
        reads.read(&bin, What::Records, false, counted(&n, Some(7)));
        assert_eq!(n.get(), 2);
    }

    #[test]
    fn a_fresh_time_is_not_kept() {
        let bins = FakeBins::new("racy");
        let bin = bins.user("S-1-5-21-1");
        let reads = Reads::new(Duration::from_secs(3600));
        let n = Cell::new(0);
        reads.read(&bin, What::Records, true, counted(&n, Some(7)));
        reads.read(&bin, What::Records, true, counted(&n, Some(7)));
        assert_eq!(
            n.get(),
            2,
            "a time younger than the margin may hide a second change"
        );
    }

    #[test]
    fn a_change_during_the_read_is_not_kept() {
        let bins = FakeBins::new("during");
        let bin = bins.user("S-1-5-21-1");
        let reads = Reads::new(Duration::ZERO);
        let n = Cell::new(0);
        reads.read(&bin, What::Records, true, || {
            n.set(n.get() + 1);
            add_entry(&bin, "$Ilate.txt");
            Some(7)
        });
        assert_eq!(
            reads.read(&bin, What::Records, true, counted(&n, Some(9))),
            Some(9)
        );
        assert_eq!(n.get(), 2);
    }

    #[test]
    fn hold_s_own_change_forgets() {
        let bins = FakeBins::new("forget");
        let bin = bins.user("S-1-5-21-1");
        let reads = Reads::new(Duration::ZERO);
        let n = Cell::new(0);
        reads.read(&bin, What::Records, true, counted(&n, Some(7)));
        reads.forget();
        reads.read(&bin, What::Records, true, counted(&n, Some(7)));
        assert_eq!(n.get(), 2);
    }

    #[test]
    fn nothing_read_is_not_kept() {
        let bins = FakeBins::new("none");
        let bin = bins.user("S-1-5-21-1");
        let reads = Reads::new(Duration::ZERO);
        let n = Cell::new(0);
        assert_eq!(
            reads.read(&bin, What::Records, true, counted(&n, None)),
            None
        );
        assert_eq!(
            reads.read(&bin, What::Records, true, counted(&n, Some(7))),
            Some(7)
        );
        assert_eq!(n.get(), 2);
    }

    #[test]
    fn each_user_each_drive_and_each_count_apart() {
        let (c, d) = (FakeBins::new("drive-c"), FakeBins::new("drive-d"));
        let bins = [
            c.user("S-1-5-21-1"),
            c.user("S-1-5-21-2"),
            d.user("S-1-5-21-1"),
        ];
        let reads = Reads::new(Duration::ZERO);
        let n = Cell::new(0);
        for (i, bin) in (0u64..).zip(&bins) {
            assert_eq!(
                reads.read(bin, What::Records, true, counted(&n, Some(i))),
                Some(i)
            );
            assert_eq!(
                reads.read(bin, What::Windows, true, counted(&n, Some(10 + i))),
                Some(10 + i)
            );
        }
        assert_eq!(n.get(), 6, "one read for each folder and each count");
        add_entry(&bins[1], "$Ione.txt");
        for (i, bin) in (0u64..).zip(&bins) {
            reads.read(bin, What::Records, true, counted(&n, Some(i)));
        }
        assert_eq!(n.get(), 7, "only the changed folder is read again");
    }

    /// The cost of one look at a bin of 10,400 records, and of the three checks of a Recycle
    /// before and with the kept reads (`cargo test -p hold-win bin_reads -- --ignored --nocapture`).
    #[test]
    #[ignore = "a measure, not a check"]
    fn measure_a_bin_of_10400_records() {
        let bins = FakeBins::new("measure");
        let bin = bins.user("S-1-5-21-1");
        for i in 0..10_400u32 {
            let mut head = vec![2u8, 0, 0, 0, 0, 0, 0, 0];
            head.extend_from_slice(&u64::from(i).to_le_bytes());
            std::fs::write(bin.join(format!("$I{i:06}.txt")), head).unwrap();
        }
        std::thread::sleep(Duration::from_millis(1100));
        let look = || super::super::fastrecycle::testing::held_in_for(&bin);
        let t = std::time::Instant::now();
        for _ in 0..3 {
            look();
        }
        let before = t.elapsed();
        let reads = Reads::new(RACY);
        let t = std::time::Instant::now();
        for _ in 0..3 {
            reads.read(&bin, What::Records, true, look);
        }
        let after = t.elapsed();
        eprintln!("10,400 records, three checks: {before:?} before, {after:?} with the kept read");
    }
}
