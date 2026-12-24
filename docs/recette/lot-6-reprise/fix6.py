def ed(p, a, b, cnt=1):
    s = open(p).read()
    assert s.count(a) == cnt, (p, a[:80], s.count(a))
    open(p, 'w').write(s.replace(a, b))

p = 'crates/hold-win/src/ops/fastcopy.rs'
# clock: (since, bytes since, limit it counts for)
ed(p, '''    /// The speed limit's clock: since when, and the bytes counted since then.
    clock: Mutex<(Instant, u64)>,''', '''    /// The speed limit's clock: since when, the bytes counted since then, and the limit they
    /// count for (another one starts the clock again).
    clock: Mutex<(Instant, u64, u64)>,''')
ed(p, '''            clock: Mutex::new((Instant::now(), 0)),''', '''            clock: Mutex::new((Instant::now(), 0, 0)),''')
ed(p, '''    /// Blocks while paused; the time paused does not count against the speed limit.
    fn wait_if_paused(&self) {
        if !self.tracker.paused.load(Ordering::Relaxed) {
            return;
        }
        let from = Instant::now();
        while self.tracker.paused.load(Ordering::Relaxed) && !self.cancelled() {
            std::thread::sleep(Duration::from_millis(100));
        }
        lock(&self.clock).0 += from.elapsed();
    }''', '''    /// Blocks while paused. The speed limit's clock starts again at the resume: the time
    /// paused does not count, however many threads waited.
    fn wait_if_paused(&self) {
        if !self.tracker.paused.load(Ordering::Relaxed) {
            return;
        }
        while self.tracker.paused.load(Ordering::Relaxed) && !self.cancelled() {
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut c = lock(&self.clock);
        *c = (Instant::now(), 0, c.2);
    }''')
ed(p, '''    /// Waits as long as `bytes` more take at the speed limit. A limit changed meanwhile starts
    /// its clock again; without one, the clock follows, so that a limit set later does not
    /// count the bytes before it.
    fn throttle(&self, bytes: u64) {
        let limit = self.tracker.limit.load(Ordering::Relaxed);
        let wait = {
            let mut c = lock(&self.clock);
            if limit == 0 {
                *c = (Instant::now(), 0);
                return;
            }
            c.1 += bytes;
            let due = Duration::from_secs_f64(c.1 as f64 / limit as f64);
            let wait = due.saturating_sub(c.0.elapsed());
            // (a late clock, after a long stall, gives no burst: at most a second ahead)
            if c.0.elapsed() > due + Duration::from_secs(1) {
                *c = (Instant::now(), 0);
            }
            wait
        };
        if !wait.is_zero() {
            std::thread::sleep(wait.min(Duration::from_millis(500)));
        }
    }''', '''    /// Waits as long as `bytes` more take at the speed limit, whole, in slices that look at
    /// Annuler and Pause. A limit changed starts the clock again, as does none: the bytes before
    /// it are not counted against the new one.
    fn throttle(&self, bytes: u64) {
        let limit = self.tracker.limit.load(Ordering::Relaxed);
        let wait = {
            let mut c = lock(&self.clock);
            if limit != c.2 {
                *c = (Instant::now(), 0, limit);
            }
            if limit == 0 {
                return;
            }
            c.1 += bytes;
            let due = Duration::from_secs_f64(c.1 as f64 / limit as f64);
            let wait = due.saturating_sub(c.0.elapsed());
            // (a late clock, after a long stall, gives no burst: at most a second ahead)
            if c.0.elapsed() > due + Duration::from_secs(1) {
                *c = (Instant::now(), 0, limit);
            }
            wait
        };
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero()
                || self.cancelled()
                || self.tracker.paused.load(Ordering::Relaxed)
                || self.tracker.limit.load(Ordering::Relaxed) != limit
            {
                return;
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
    }''')

# finish: a NotVerified also says what the shell left
ed(p, '''    if !checked.is_empty() {
        return Err(checked.into());
    }''', '''    if !checked.is_empty() {
        // (what the shell's engine left is said with it)
        return Err(NotVerified { left, ..checked }.into());
    }''')
ed(p, '''    /// (source, copy, Windows' error) of copies that could not be read back.
    pub unreadable: Vec<(PathBuf, PathBuf, i32)>,
}''', '''    /// (source, copy, Windows' error) of copies that could not be read back.
    pub unreadable: Vec<(PathBuf, PathBuf, i32)>,
    /// Items the shell's engine left in the same operation, as [`PartlyDone`] says them.
    pub left: usize,
}''')

# check: source unreadable -> size and time; progress by bytes; cancel inside
ed(p, '''                    let same = match full {
                        false => Ok(same_meta(a, b)),
                        true => match same_bytes(a, b) {
                            // (the source unreadable: nothing is said of the copy)
                            Err(Unread::Source) => Ok(true),
                            Err(Unread::Copy(code)) => Err(code),
                            Ok(same) => Ok(same && same_meta(a, b)),
                        },
                    };''', '''                    let same = match full {
                        false => Ok(same_meta(a, b)),
                        true => match same_bytes(a, b, tracker, &read) {
                            // (the source unreadable: its size and time, as without the check)
                            Err(Unread::Source) => Ok(same_meta(a, b)),
                            Err(Unread::Copy(code)) => Err(code),
                            // (the result is not used)
                            Err(Unread::Cancelled) => return,
                            Ok(same) => Ok(same && same_meta(a, b)),
                        },
                    };''')
ed(p, '''                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if full && let Some(tell) = &tracker.on_verify {
                        tell((n * 1000 / pairs.len()) as u32);
                    }''', '''                    if full {
                        // (a file not read whole, the source's size: the bytes still count)
                        let size = std::fs::metadata(a).map_or(0, |m| m.len());
                        let _ = size;
                    }''')
ed(p, '''    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);''', '''    let next = AtomicUsize::new(0);
    // (the bytes compared, for « Vérification · n % »: the copies' sizes in all)
    let total: u64 = match full {
        true => pairs
            .iter()
            .map(|(a, _)| std::fs::metadata(a).map_or(0, |m| m.len()))
            .sum::<u64>()
            .max(1),
        false => 1,
    };
    let done = AtomicU64::new(0);
    let told = AtomicU32::new(0);
    let read = |bytes: u64| {
        let d = done.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let permille = (u128::from(d.min(total)) * 1000 / u128::from(total)) as u32;
        // (never back, as several threads tell)
        if told.fetch_max(permille, Ordering::Relaxed) < permille
            && let Some(tell) = &tracker.on_verify
        {
            tell(permille);
        }
    };''')
ed(p, '''/// What could not be read when a copy was compared with its source.
enum Unread {
    /// The source (changed or locked since): the copy is not blamed.
    Source,
    /// The copy, with Windows' error.
    Copy(i32),
}''', '''/// What could not be read when a copy was compared with its source.
enum Unread {
    /// The source (changed or locked since): the copy is not blamed.
    Source,
    /// The copy, with Windows' error.
    Copy(i32),
    /// The operation was cancelled meanwhile.
    Cancelled,
}''')
ed(p, '''/// Whether `a` and its copy `b` hold the same bytes; `b` is read past the cache (what the
/// disk holds, not what was just written to memory).
fn same_bytes(a: &Path, b: &Path) -> Result<bool, Unread> {''', '''/// Whether `a` and its copy `b` hold the same bytes; `b` is read past the cache (what the
/// disk holds, not what was just written to memory). Each chunk is told to `read`, and
/// looks at Annuler and Pause.
fn same_bytes(
    a: &Path,
    b: &Path,
    tracker: &Tracker,
    read: &dyn Fn(u64),
) -> Result<bool, Unread> {''')
ed(p, '''    let code = |e: std::io::Error| e.raw_os_error().unwrap_or(0);''', '''    // (an error without Windows' code: « cannot read from the device »)
    let code = |e: std::io::Error| e.raw_os_error().unwrap_or(ERROR_READ_FAULT);''')
ed(p, '''    let mut bb = Aligned::new(CHUNK).ok_or(Unread::Copy(0))?;''', '''    let mut bb = Aligned::new(CHUNK).ok_or(Unread::Copy(ERROR_NOT_ENOUGH_MEMORY))?;''')
ed(p, '''    loop {
        let n = fb.read(bb).map_err(|e| Unread::Copy(code(e)))?;
        if n == 0 {
            return Ok(fa.read(&mut ba[..1]).map_err(|_| Unread::Source)? == 0);
        }''', '''    loop {
        while tracker.paused.load(Ordering::Relaxed) && !tracker.cancelled() {
            std::thread::sleep(Duration::from_millis(100));
        }
        if tracker.cancelled() {
            return Err(Unread::Cancelled);
        }
        let n = fb.read(bb).map_err(|e| Unread::Copy(code(e)))?;
        if n == 0 {
            return Ok(fa.read(&mut ba[..1]).map_err(|_| Unread::Source)? == 0);
        }''')
ed(p, '''        if ba[..n] != bb[..n] {
            return Ok(false);
        }
    }
}''', '''        if ba[..n] != bb[..n] {
            return Ok(false);
        }
        read(n as u64);
        // (a short read is the end: no unbuffered read at an offset off the sector)
        if n < CHUNK {
            return Ok(fa.read(&mut ba[..1]).map_err(|_| Unread::Source)? == 0);
        }
    }
}

/// Windows' `ERROR_NOT_ENOUGH_MEMORY`.
const ERROR_NOT_ENOUGH_MEMORY: i32 = 8;
/// Windows' `ERROR_READ_FAULT`.
const ERROR_READ_FAULT: i32 = 30;''')
ed(p, 'use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};',
   'use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};')

p = 'crates/hold-core/src/settings/prefs.rs'
ed(p, '''    /// `copies.speedLimit`: MB/s (of 1 000 000 bytes), `None` without limit.''',
   '''    /// `copies.speedLimit`: MB/s (of 1 048 576 bytes, as the cards count), `None` without limit.''')

p = 'crates/hold-engine/src/windows/ops.rs'
ed(p, '''            for (_, copy, code) in &n.unreadable {
                let name = name_of(copy);
                let why = code_text(*code);
                let message = messages::copy_unreadable(&name, &why);
                self.failed(&name, message, CheckFailed::Unreadable);
            }''', '''            for (_, copy, code) in &n.unreadable {
                let name = name_of(copy);
                let why = code_text(*code);
                let message = messages::copy_unreadable(&name, &why);
                self.failed(&name, message, CheckFailed::Unreadable);
            }
            if n.left > 0 {
                self.fail(words::left(n.left), words::NO_SHELL);
            }''')
