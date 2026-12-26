//! Archives crafted to hang Hold, to end it, or to turn it against the files that are there. Every
//! one is made here, byte by byte where no writer would write it, and has a time to be read in.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use super::samples::*;
use super::*;
use crate::{Extract, Secret, Stats, Table, Taken, Watcher, check, clashes, extract, read_member};

/// What `f` gives, or a failure when it takes too long: its thread is then left behind.
fn soon<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = channel();
    std::thread::spawn(move || tx.send(f()));
    rx.recv_timeout(Duration::from_secs(30))
        .unwrap_or_else(|e| panic!("{what}: {e}"))
}

/// The longest a step of [`step_by_step`] may take.
const STEP: Duration = Duration::from_secs(60);

/// As `soon` for what runs in steps: `f` names each before it starts it, and each has a minute. A
/// thread that is starved for ever ends no step; one that is only slowed ends each in time, however
/// long the whole then takes.
fn step_by_step(what: &str, f: impl FnOnce(&dyn Fn(String)) + Send + 'static) {
    let (tx, rx) = channel();
    let thread = std::thread::spawn(move || f(&|step| tx.send(step).unwrap()));
    let mut step = String::from("the start");
    let begun = Instant::now();
    loop {
        match rx.recv_timeout(STEP) {
            Ok(next) => step = next,
            // done, or ended by a panic: its own message is the failure's
            Err(RecvTimeoutError::Disconnected) => break,
            Err(e) => panic!(
                "{what}, {step}: {e}, the step after {} s, the whole after {:.1} s",
                STEP.as_secs(),
                begun.elapsed().as_secs_f64(),
            ),
        }
    }
    if let Err(panic) = thread.join() {
        std::panic::resume_unwind(panic);
    }
}

/// The same on a small stack: what grows with the depth of an archive ends the test program.
fn on_a_small_stack(f: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(192 << 10);
    thread.spawn(f).unwrap().join().unwrap();
}

type Hook<'a> = &'a (dyn Fn(&str, &Path) + Sync);

/// Calls `hook` for all it is told. Replaced files go to `bin`.
struct Hooked<'a> {
    bin: PathBuf,
    hook: Hook<'a>,
    cancel: AtomicBool,
    wrote: std::sync::Mutex<Vec<PathBuf>>,
}

impl<'a> Hooked<'a> {
    fn new(out: &Path, hook: Hook<'a>) -> Self {
        fs::create_dir_all(out.join("bin")).unwrap();
        Hooked {
            bin: out.join("bin"),
            hook,
            cancel: AtomicBool::new(false),
            wrote: Default::default(),
        }
    }
}

impl Watcher for Hooked<'_> {
    fn check(&self) -> Result<()> {
        (self.hook)("check", Path::new(""));
        match self.cancel.load(Ordering::SeqCst) {
            true => Err(ArchiveError::Cancelled),
            false => Ok(()),
        }
    }
    fn progress(&self, _: u64, _: u64) {}
    fn replacing(&self, old: &Path) -> std::io::Result<()> {
        fs::rename(old, self.bin.join(old.file_name().unwrap()))?;
        (self.hook)("replacing", old);
        Ok(())
    }
    fn wrote(&self, path: &Path, _: &Path) {
        self.wrote.lock().unwrap().push(path.into());
    }
}

fn run(
    file: &Path,
    dest: &Path,
    taken: &[(&str, Taken)],
    password: Option<&Secret>,
    w: &dyn Watcher,
) -> Result<Stats> {
    let taken: HashMap<_, _> = taken
        .iter()
        .map(|(p, t)| (dest.join(p), t.clone()))
        .collect();
    let x = Extract {
        file,
        only: &[],
        strip: "",
        dest,
        taken: &taken,
        password,
        keep_free: 0,
        anyway: false,
    };
    extract(&x, &Table::read(file, password, &|| false)?, w)
}

const NOTHING: Hook = &|_, _| {};

// ---------------------------------------------------------------- 7z, byte by byte

/// 7z's number.
fn num(v: u64) -> Vec<u8> {
    match v {
        0..0x80 => vec![v as u8],
        _ => [&[0xFF][..], &v.to_le_bytes()].concat(),
    }
}

/// A coder's method and properties.
type Coder<'a> = (&'a [u8], &'a [u8]);

/// One packed stream of `packed` bytes from `at`, decoded by one coder into `sizes`.
fn streams(coder: Coder, at: u64, packed: u64, sizes: &[u64], parts: bool) -> Vec<u8> {
    let (id, properties) = coder;
    let mut b = [&[6][..], &num(at), &[1, 9], &num(packed), &[0]].concat();
    b.extend([7, 0x0B, 1, 0, 1]);
    b.push(id.len() as u8 | if properties.is_empty() { 0 } else { 0x20 });
    b.extend(id);
    if !properties.is_empty() {
        b.push(properties.len() as u8);
        b.extend(properties);
    }
    b.push(0x0C);
    b.extend(num(sizes.iter().sum()));
    b.push(0);
    if parts {
        b.extend([8, 0x0D]);
        b.extend(num(sizes.len() as u64));
        b.push(9);
        sizes[..sizes.len() - 1]
            .iter()
            .for_each(|s| b.extend(num(*s)));
        b.push(0);
    }
    b.push(0);
    b
}

/// The files `f0`, `f1`… of `sizes`, in one block.
fn header(coder: Coder, packed: u64, sizes: &[u64]) -> Vec<u8> {
    let mut names = vec![0];
    for i in 0..sizes.len() {
        names.extend(format!("f{i}\0").encode_utf16().flat_map(u16::to_le_bytes));
    }
    let mut b = vec![1, 4];
    b.extend(streams(coder, 0, packed, sizes, true));
    b.push(5);
    b.extend(num(sizes.len() as u64));
    b.push(0x11);
    b.extend(num(names.len() as u64));
    b.extend(names);
    b.extend([0, 0]);
    b
}

fn sevenz_of(packed: &[u8], header: &[u8]) -> Vec<u8> {
    let mut start = (packed.len() as u64).to_le_bytes().to_vec();
    start.extend((header.len() as u64).to_le_bytes());
    start.extend(crc32fast::hash(header).to_le_bytes());
    let crc = crc32fast::hash(&start).to_le_bytes();
    [
        b"7z\xBC\xAF\x27\x1C\0\x04",
        &crc[..],
        &start,
        packed,
        header,
    ]
    .concat()
}

const LZMA2: &[u8] = &[0x21];
const LZMA: &[u8] = &[3, 1, 1];
const PPMD: &[u8] = &[3, 4, 1];
const ZSTD: &[u8] = &[4, 0xF7, 0x11, 1];

/// A block: its coders, each reading what the next one gives, the bytes the last one reads, and
/// what each gives.
type Chain<'a> = (&'a [Coder<'a>], u64, &'a [u64]);

/// Blocks of a file each, packed one after the other.
fn chains(blocks: &[Chain]) -> Vec<u8> {
    let count = num(blocks.len() as u64);
    let mut b = [&[6, 0][..], &count, &[9]].concat();
    blocks.iter().for_each(|b2| b.extend(num(b2.1)));
    b.extend([0, 7, 0x0B]);
    b.extend(&count);
    b.push(0);
    for (coders, ..) in blocks {
        b.push(coders.len() as u8);
        for (id, properties) in *coders {
            b.push(id.len() as u8 | if properties.is_empty() { 0 } else { 0x20 });
            b.extend(*id);
            if !properties.is_empty() {
                b.push(properties.len() as u8);
                b.extend(*properties);
            }
        }
        (1..coders.len() as u8).for_each(|i| b.extend([i - 1, i]));
    }
    b.push(0x0C);
    let sizes = blocks.iter().flat_map(|b| b.2);
    sizes.for_each(|size| b.extend(num(*size)));
    b.extend([0, 0]);
    b
}

/// The header of files `f0`, `f1`…, each alone in its block.
fn header_of(blocks: &[Chain]) -> Vec<u8> {
    let streams = chains(blocks);
    let one = header((&[0], &[]), 0, &vec![0; blocks.len()]);
    let files = find(&one, &[0, 5, blocks.len() as u8, 0x11]) + 1;
    // (with the description of the parts, here none: the readers want it)
    let streams = &streams[..streams.len() - 1];
    [&[1, 4][..], streams, &[8, 0, 0], &one[files..]].concat()
}

/// LZMA2 that packs nothing, with its end: the bytes go through the dictionary all the same.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    for (i, piece) in data.chunks(1 << 16).enumerate() {
        b.push(if i == 0 { 1 } else { 2 });
        b.extend((piece.len() as u16).wrapping_sub(1).to_be_bytes());
        b.extend(piece);
    }
    b.push(0);
    b
}

/// A 7z whose header went through `n` coders of LZMA2, each with the dictionary `dictionary`
/// stands for.
fn packed_again_and_again(header: &[u8], n: usize, dictionary: u8) -> Vec<u8> {
    let (mut level, mut sizes) = (header.to_vec(), vec![header.len() as u64]);
    for _ in 1..n {
        level = stored(&level);
        sizes.push(level.len() as u64);
    }
    let packed = [lzma2(&level), vec![0]].concat();
    let properties = [dictionary];
    let coders = vec![(LZMA2, &properties[..]); n];
    let described = chains(&[(&coders, packed.len() as u64, &sizes)]);
    sevenz_of(&packed, &[vec![0x17], described].concat())
}

/// An LZMA2 stream, without its end.
fn lzma2(data: &[u8]) -> Vec<u8> {
    let mut options = lzma_rust2::Lzma2Options::with_preset(1);
    options.lzma_options.dict_size = 1 << 20;
    let mut w = lzma_rust2::Lzma2Writer::new(Vec::new(), options);
    w.write_all(data).unwrap();
    let mut packed = w.finish().unwrap();
    assert_eq!(packed.pop(), Some(0));
    packed
}

/// The stream breaks in the second file. The crate that reads what rarchive gave up on fails there
/// once, and then loops for ever if it is read again.
#[test]
fn a_decoder_that_failed_is_not_read_again() {
    let out = tmp("hostile-again");
    let mut packed = [lzma2(&noise(1, 200_000)), vec![0]].concat();
    let sizes = [60_000, 40_000, 40_000, 60_000];
    // the first chunk that begins in it (noise is stored: a byte that says so, two for the size)
    let (mut at, mut unpacked) = (0, 0);
    while unpacked < 60_000 {
        assert!(matches!(packed[at], 1 | 2));
        let size = usize::from(u16::from_be_bytes([packed[at + 1], packed[at + 2]])) + 1;
        (at, unpacked) = (at + 3 + size, unpacked + size);
    }
    assert!(unpacked < 100_000);
    let with = |packed: &[u8]| {
        let arch = out.join("x.7z");
        let header = header((LZMA2, &[16]), packed.len() as u64, &sizes);
        fs::write(&arch, sevenz_of(packed, &header)).unwrap();
        arch
    };
    let arch = with(&packed);
    let honest = check(&arch, None, &Hooked::new(&out, NOTHING)).unwrap();
    assert_eq!((honest.files, honest.damaged.len()), (4, 0));

    packed[at] = 0x55;
    let (arch, dest) = (with(&packed), out.join("d"));
    let o = out.clone();
    // (in steps: a busy machine slows each, a decoder read again for ever ends none)
    step_by_step("a 7z", move |step| {
        let w = Hooked::new(&o, NOTHING);
        let names = |f: &[crate::Failure]| f.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        step("the check".into());
        let checked = check(&arch, None, &w).unwrap();
        assert_eq!(names(&checked.damaged), ["f1", "f2", "f3"]);
        step("the extraction".into());
        let stats = run(&arch, &dest, &[], None, &w).unwrap();
        assert_eq!(
            (stats.files, names(&stats.failed)),
            (1, names(&checked.damaged))
        );
        step("the reading of a file".into());
        let last = read_member(&arch, "f3", 1 << 20, None, &|| false);
        assert_eq!(last.err(), Some(ArchiveError::Damaged(Some("f3".into()))));
    });
    let _ = fs::remove_dir_all(&out);
}

/// `n` literals as LZMA packs them (64 of noise, then zeros), in a chunk that says it holds 1 MB:
/// for this `n` the input ends inside a symbol, where rarchive 0.1.2 panics (`lzma.rs`, the first
/// assertion of `decode`).
fn chunk_that_panics() -> Vec<u8> {
    struct Encoder {
        low: u64,
        range: u32,
        cache: u8,
        pending: u64,
        out: Vec<u8>,
    }
    impl Encoder {
        fn shift(&mut self) {
            if (self.low as u32) < 0xFF00_0000 || self.low >> 32 != 0 {
                let carry = (self.low >> 32) as u8;
                self.out.push(self.cache.wrapping_add(carry));
                for _ in 1..self.pending {
                    self.out.push(0xFF_u8.wrapping_add(carry));
                }
                self.pending = 0;
                self.cache = (self.low >> 24) as u8;
            }
            self.pending += 1;
            self.low = (self.low & 0x00FF_FFFF) << 8;
        }
        fn bit(&mut self, p: &mut u16, bit: bool) {
            let bound = (self.range >> 11) * u32::from(*p);
            if bit {
                self.low += u64::from(bound);
                self.range -= bound;
                *p -= *p >> 5;
            } else {
                self.range = bound;
                *p += (2048 - *p) >> 5;
            }
            while self.range < 1 << 24 {
                self.range <<= 8;
                self.shift();
            }
        }
    }
    let n = 259_525u64;
    let mut e = Encoder {
        low: 0,
        range: u32::MAX,
        cache: 0,
        pending: 1,
        out: Vec::new(),
    };
    let (mut is_match, mut literal) = (1024, [1024; 256]);
    let mut x = (n * 77) | 1;
    for i in 0..n {
        e.bit(&mut is_match, false);
        let mut byte = 0;
        if i < 64 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            byte = x as u8;
        }
        let mut at = 1;
        for k in (0..8).rev() {
            let bit = byte >> k & 1 == 1;
            e.bit(&mut literal[at], bit);
            at = at << 1 | usize::from(bit);
        }
    }
    (0..5).for_each(|_| e.shift());
    let [_, _, a, b] = (e.out.len() as u32 - 1).to_be_bytes();
    // (state, properties and dictionary reset; 1 MB - 1 in 21 bits)
    [&[0xE0 | 0x0F, 0xFF, 0xFF, a, b, 0][..], &e.out].concat()
}

/// Decoded ahead on another thread, the panic would be waited for, for ever.
#[test]
fn a_decoder_that_panics_is_not_waited_for() {
    let out = tmp("hostile-panic");
    let packed = [
        lzma2(&vec![0; 17 << 20]),
        chunk_that_panics(),
        lzma2(&vec![0; 1 << 20]),
        vec![0],
    ]
    .concat();
    let header = header((LZMA2, &[16]), packed.len() as u64, &[19 << 20]);
    let arch = out.join("x.7z");
    fs::write(&arch, sevenz_of(&packed, &header)).unwrap();
    assert!(packed.len() < 20_000);
    let (o, dest) = (out.clone(), out.join("d"));
    // (in steps: a busy machine slows each, a panic waited for ends none)
    step_by_step("a 7z", move |step| {
        let w = Hooked::new(&o, NOTHING);
        let damaged = |what: &str, e: Option<ArchiveError>| {
            assert!(matches!(e, Some(ArchiveError::Damaged(_))), "{what}: {e:?}");
        };
        step("the extraction".into());
        damaged("extract", run(&arch, &dest, &[], None, &w).err());
        assert!(is_empty(&dest));
        step("the check".into());
        damaged("check", check(&arch, None, &w).err());
        step("the reading of a file".into());
        let read = read_member(&arch, "f0", 64 << 20, None, &|| false);
        damaged("read", read.err());
    });
    let _ = fs::remove_dir_all(&out);
}

/// Keeps every processor busy, twice over, until it is dropped: with one thread for each, starved
/// threads still ran often enough to end in time. One test at a time: two of these would only slow
/// each other.
struct Busy {
    stop: std::sync::Arc<AtomicBool>,
    _alone: std::sync::MutexGuard<'static, ()>,
}

impl Busy {
    fn new() -> Busy {
        static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        // (a test that failed while it held the lock does not fail the other one)
        let alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
        for _ in 0..2 * threads {
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            });
        }
        Busy {
            stop,
            _alone: alone,
        }
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A busy machine slows the reading and breaks nothing: each step ends in its minute, with what it
/// should give, and an archive whose decoder panicked leaves nothing behind that the next ones
/// would wait for. The whole is not timed: on a busy Windows, each wait for another thread costs a
/// turn of the processor, and these small archives wait often, so that the whole was seen to take
/// more than ten times as long as on a calm machine while each step ended within a second. The
/// priority of the threads that read, which no time can tell (Windows runs even the lowest now and
/// then), is asked of them: [`the_threads_that_read_have_a_normal_priority`].
#[test]
fn a_busy_machine_only_slows_the_reading() {
    let out = tmp("hostile-busy");
    let packed = [lzma2(&vec![0; 1 << 20]), chunk_that_panics(), vec![0]].concat();
    let header = header((LZMA2, &[16]), packed.len() as u64, &[2 << 20]);
    let bad = out.join("bad.7z");
    fs::write(&bad, sevenz_of(&packed, &header)).unwrap();
    let data = noise(1, 300_000);
    let items: [Item; 3] = [("a", &data), ("d/b", &data[1..]), ("c", b"c")];
    let good = ["x.7z", "x.rar", "x.zip"].map(|name| archive(&out.join(name), &items));
    let o = out.clone();
    let busy = Busy::new();
    step_by_step("busy", move |step| {
        let w = Hooked::new(&o, NOTHING);
        for i in 0..2 {
            step(format!("round {i}, the hostile one"));
            let e = check(&bad, None, &w).err();
            assert!(matches!(e, Some(ArchiveError::Damaged(_))), "{e:?}");
            for arch in &good {
                let name = |what| format!("round {i}, {what} of {arch:?}");
                step(name("the check"));
                let c = check(arch, None, &w).unwrap();
                assert_eq!((c.files, c.damaged.len()), (3, 0), "{arch:?}");
                step(name("the extraction"));
                let st = run(arch, &o.join(format!("d{i}")), &[], None, &w).unwrap();
                assert_eq!((st.files, st.failed.len()), (3, 0), "{arch:?}");
                step(name("the reading of a file"));
                let got = read_member(arch, "d/b", 1 << 20, None, &|| false);
                assert!(got.unwrap() == data[1..], "{arch:?}");
            }
        }
    });
    drop(busy);
    let _ = fs::remove_dir_all(&out);
}

/// On Windows, rarchive's threads run by default at the lowest priority, without the boost that
/// Windows gives to those that waited: while other programs keep all the processors busy they
/// hardly run, and hear a cancel late. What reads has the priority of any thread (`own::prepare`):
/// asked of the threads that write the files themselves, so that no busy machine is needed.
#[cfg(windows)]
#[test]
fn the_threads_that_read_have_a_normal_priority() {
    use std::sync::Mutex;
    use std::thread::ThreadId;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn GetThreadPriority(thread: isize) -> i32;
        fn GetThreadPriorityBoost(thread: isize, disabled: *mut i32) -> i32;
    }
    const THREAD_PRIORITY_NORMAL: i32 = 0;
    /// Each thread that the reading calls back on: its priority, and whether its boost is off.
    #[derive(Default)]
    struct Seen(Mutex<Vec<(ThreadId, i32, i32)>>);
    impl Seen {
        fn note(&self) {
            let mut off = 0;
            // SAFETY: plain Win32 calls on the current thread's pseudo-handle
            let (priority, read) = unsafe {
                let me = GetCurrentThread();
                (GetThreadPriority(me), GetThreadPriorityBoost(me, &mut off))
            };
            assert_ne!(read, 0, "GetThreadPriorityBoost");
            let id = std::thread::current().id();
            self.0.lock().unwrap().push((id, priority, off));
        }
    }
    impl Watcher for Seen {
        fn check(&self) -> Result<()> {
            self.note();
            Ok(())
        }
        fn progress(&self, _: u64, _: u64) {}
        fn replacing(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn wrote(&self, _: &Path, _: &Path) {
            self.note();
        }
    }
    let out = tmp("hostile-priority");
    let data = noise(1, 300_000);
    let items: [Item; 3] = [("a", &data), ("d/b", &data[1..]), ("c", b"c")];
    let caller = std::thread::current().id();
    for name in ["x.7z", "x.rar", "x.zip"] {
        let arch = archive(&out.join(name), &items);
        let seen = Seen::default();
        let st = run(&arch, &out.join(format!("d-{name}")), &[], None, &seen).unwrap();
        assert_eq!((st.files, st.failed.len()), (3, 0), "{name}");
        let seen = seen.0.into_inner().unwrap();
        let theirs: Vec<_> = seen.iter().filter(|s| s.0 != caller).collect();
        assert!(
            !theirs.is_empty(),
            "{name}: read on threads of rarchive's own"
        );
        for (_, priority, off) in theirs {
            assert_eq!((*priority, *off), (THREAD_PRIORITY_NORMAL, 0), "{name}");
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// Over 4 MB, a thread of rarchive's decodes ahead of the one that writes, which waits for it. The
/// cancel comes as soon as a file is begun, long before its end; or after a while, if nothing is
/// ever decoded.
#[test]
fn a_cancel_is_heard_on_a_busy_machine() {
    let out = tmp("hostile-busy-cancel");
    let packed = stored(&vec![7; 12 << 20]);
    let header = header((LZMA2, &[16]), packed.len() as u64, &[12 << 20]);
    let arch = out.join("x.7z");
    fs::write(&arch, sevenz_of(&packed, &header)).unwrap();
    let busy = Busy::new();
    let o = out.clone();
    let e = soon("a cancel", move || {
        let (dest, begun) = (o.join("d"), Instant::now());
        let w = std::sync::OnceLock::<&Hooked>::new();
        let hook = |what: &str, _: &Path| {
            let late = begun.elapsed() > Duration::from_secs(5);
            // (hidden, under a name of its own until it is whole)
            let writing = || fs::read_dir(&dest).is_ok_and(|mut all| all.next().is_some());
            if what == "check" && (late || writing()) {
                w.get().unwrap().cancel.store(true, Ordering::SeqCst);
            }
        };
        let hooked = Hooked::new(&o, &hook);
        let _ = w.set(&hooked);
        let e = run(&arch, &dest, &[], None, &hooked).err();
        assert!(hooked.cancel.load(Ordering::SeqCst) && is_empty(&dest));
        e
    });
    drop(busy);
    assert_eq!(e, Some(ArchiveError::Cancelled));
    let _ = fs::remove_dir_all(&out);
}

/// `[a, b, c, d]` is a dictionary of 4 GB.
const HUGE: &[u8] = &[93, 0xFF, 0xFF, 0xFF, 0xFF];

#[test]
fn a_header_that_asks_for_gigabytes_is_damaged() {
    let out = tmp("hostile-header");
    let arch = out.join("x.7z");
    let table = |packed: &[u8], header: &[u8]| {
        fs::write(&arch, sevenz_of(packed, header)).unwrap();
        Table::read(&arch, None, &|| false).map(|t| t.counts())
    };
    let pack = |coder: Coder, at, packed: &[u8], size| {
        let streams = streams(coder, at, packed.len() as u64, &[size], false);
        [vec![0x17], streams].concat()
    };
    let damaged = Err(ArchiveError::Damaged(None));

    // an honest one, packed as 7-Zip packs it
    let inner = header((&[0], &[]), 5, &[2, 3]);
    let options = lzma_rust2::LzmaOptions::with_preset(1);
    let mut w = lzma_rust2::LzmaWriter::new_no_header(Vec::new(), &options, false).unwrap();
    w.write_all(&inner).unwrap();
    let packed = w.finish().unwrap();
    let properties = [&[options.get_props()][..], &options.dict_size.to_le_bytes()].concat();
    let all = [&b"hello"[..], &packed].concat();
    let size = inner.len() as u64;
    let honest = pack((LZMA, &properties), 5, &packed, size);
    assert_eq!(table(&all, &honest), Ok((0, 2)));
    let read = read_member(&arch, "f1", 10, None, &|| false);
    assert_eq!(read.unwrap(), b"llo");

    assert_eq!(table(&all, &pack((LZMA, HUGE), 5, &packed, size)), damaged);
    assert_eq!(
        table(&all, &pack((LZMA2, &[40]), 5, &packed, size)),
        damaged
    );
    // (257 MB)
    let more = [93, 0, 0, 0, 0x10 + 1];
    assert_eq!(table(&all, &pack((LZMA, &more), 5, &packed, size)), damaged);
    // (each under the limit, not their sum: 2 of 192 MB; 2 of 96 MB and 2 of 1 MB are)
    for (n, dictionary, opens) in [(2, 31, false), (2, 29, true), (2, 16, true)] {
        let bytes = packed_again_and_again(&header((&[0], &[]), 0, &[0]), n, dictionary);
        fs::write(&arch, bytes).unwrap();
        let read = Table::read(&arch, None, &|| false).map(|t| t.counts());
        let want = if opens { Ok((0, 1)) } else { damaged.clone() };
        assert_eq!(read, want, "{n} of {dictionary}");
    }
    let long = pack((LZMA, &properties), 5, &packed, 1 << 40);
    assert_eq!(table(&all, &long), damaged);
    // packed twice: the second description is only known once the first is decoded
    let bad = pack((LZMA, HUGE), 0, &[0; 16], 100);
    let twice = pack((&[0], &[]), 0, &bad, bad.len() as u64);
    assert_eq!(table(&bad, &twice), damaged);
    // no start header: every byte of the end that looks like a header would be tried as one
    let mut lost = sevenz_of(&all, &honest);
    lost[8..32].fill(0);
    fs::write(&arch, lost).unwrap();
    let e = Table::read(&arch, None, &|| false).map(|t| t.counts());
    assert_eq!(e, damaged);
    let _ = fs::remove_dir_all(&out);
}

/// A plain header that says there are `files` files, of which nothing follows.
fn declares(files: u64) -> Vec<u8> {
    [&[1, 5][..], &num(files), &[0, 0]].concat()
}

/// A 7z whose header is packed: a few kilobytes for megabytes of zeros.
fn packed_7z(header: &[u8]) -> Vec<u8> {
    let packed = [lzma2(header), vec![0]].concat();
    let size = [header.len() as u64];
    let streams = streams((LZMA2, &[16]), 0, packed.len() as u64, &size, false);
    sevenz_of(&packed, &[vec![0x17], streams].concat())
}

/// The most memory this program ever had in use, in bytes.
#[cfg(target_os = "linux")]
fn peak() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmHWM:")).unwrap();
    line.split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<u64>()
        .unwrap()
        * 1024
}

#[cfg(target_os = "linux")]
const ALONE: &str = "HOLD_ARCHIVE_TEST_ALONE";

/// Runs one of the tests again, about `arch`, in a program of its own: the others use memory too.
#[cfg(target_os = "linux")]
fn alone(test: &str, arch: &Path, what: &str) {
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("tests::hostile_tests::{test}")])
        .env(ALONE, arch)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success(), "{what}: {said}");
    assert!(said.contains("1 passed"), "{what}: {said}");
}

/// The readers make room for as many files as a header says, before they look for them, and for the
/// dictionaries of all the coders that it went through.
#[cfg(target_os = "linux")]
#[test]
fn a_header_that_counts_millions_takes_no_memory() {
    if let Some(arch) = std::env::var_os(ALONE) {
        let begun = peak();
        let e = Table::read(Path::new(&arch), None, &|| false).err();
        let took = peak() - begun;
        assert!(took < 16 << 20, "{} MB, {e:?}", took >> 20);
        let refused = [ArchiveError::TooBig, ArchiveError::Damaged(None)];
        assert!(e.is_some_and(|e| refused.contains(&e)));
        return;
    }
    let out = tmp("hostile-counts-memory");
    let mut header = declares(8_000_000);
    header.resize(8_100_000, 0);
    // half a million blocks of a coder with 64 inputs, the packed streams 0 to 63, and no stream
    let n = 500_000;
    let block: Vec<u8> = [1, 0x11, 0, 64, 1].into_iter().chain(0..64).collect();
    let inputs = [
        &[1, 4, 6, 0, 0, 9, 0, 7, 0x0B][..],
        &num(n as u64),
        &[0],
        &block.repeat(n),
        &[0x0C],
        &vec![0; n],
        &[0, 8, 0, 0, 5, 0, 0, 0],
    ]
    .concat();
    // an honest header but for its padding, that fills ten dictionaries of 256 MB
    let padding = [&[0x19][..], &num(1 << 20), &vec![0; 1 << 20]].concat();
    let padded = [&[1, 5, 0][..], &padding.repeat(24), &[0, 0]].concat();
    // coders whose dictionaries are nothing, and whose tables of literals take 6 MB each
    let literals: Coder = (LZMA, &[44, 0, 16, 0, 0]);
    let literals = chains(&[(&[literals; 60], 16, &[100; 60])]);
    let arch = out.join("x.7z");
    for (what, bytes) in [
        ("packed", packed_7z(&header)),
        ("plain", sevenz_of(&[], &header)),
        ("inputs", packed_7z(&inputs)),
        ("chained", packed_again_and_again(&padded, 10, 32)),
        (
            "literals",
            sevenz_of(&[0; 16], &[vec![0x17], literals].concat()),
        ),
    ] {
        assert!(what == "plain" || bytes.len() < 30_000);
        fs::write(&arch, bytes).unwrap();
        alone("a_header_that_counts_millions_takes_no_memory", &arch, what);
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn every_count_of_a_header_has_a_limit() {
    let out = tmp("hostile-counts");
    let arch = out.join("x.7z");
    let read = |bytes: Vec<u8>| {
        fs::write(&arch, bytes).unwrap();
        Table::read(&arch, None, &|| false).map(|t| t.counts())
    };
    // up to the count, which is all that is read
    let streams = |n| [&[1, 4, 6, 0][..], &num(n)].concat();
    let blocks = |n| [&[1, 4, 7, 0x0B][..], &num(n), &[0]].concat();
    let coders = |n| [&blocks(1)[..], &num(n)].concat();
    let inputs = |n| [&coders(1)[..], &[0x10], &num(n)].concat();
    let one = header((&[0], &[]), 5, &[5]);
    let parts = find(&one, &[8, 0x0D]) + 2;
    let parts = |n| [&one[..parts], &num(n)].concat();
    let million = 1_000_000;
    for (what, header) in [
        ("files", declares(2 * million + 1)),
        ("no such number", declares(u64::MAX)),
        ("streams", streams(4 * million + 1)),
        ("blocks", blocks(2 * million + 1)),
        ("coders", coders(65)),
        ("inputs", inputs(65)),
        ("parts", parts(2 * million + 1)),
    ] {
        // (as long as it says, or the readers' own look at that would refuse it)
        let mut header = header;
        header.resize(header.len().max(4_100_000), 0);
        let big = Err(ArchiveError::TooBig);
        assert_eq!(read(sevenz_of(&[], &header)), big, "{what}");
        assert_eq!(read(packed_7z(&header)), big, "{what}, packed");
    }
    // those of all the blocks, with their coders
    let block = [&[4][..], &[1, 0].repeat(4), &[0; 6]].concat();
    let n = 700_000;
    let many = [
        &streams(n)[..],
        &[0],
        &blocks(n)[2..],
        &block.repeat(n as usize),
    ]
    .concat();
    assert_eq!(read(packed_7z(&many)), Err(ArchiveError::TooBig));

    let _ = fs::remove_dir_all(&out);
}

/// Each count is within its limit, all together they are not.
#[test]
fn a_header_has_one_memory_ceiling() {
    let out = tmp("hostile-ceiling");
    let arch = out.join("x.7z");
    let n = 1_000_000;
    // a million blocks of a file each, then as many empty files
    let header = [
        &[1, 4, 6, 0][..],
        &num(n as u64),
        &[9],
        &vec![0; n],
        &[0, 7, 0x0B],
        &num(n as u64),
        &[0],
        &[1, 1, 0].repeat(n),
        &[0x0C],
        &vec![0; n],
        &[0, 8, 0, 0, 5],
        &num(2 * n as u64),
        &[0, 0],
    ]
    .concat();
    fs::write(&arch, packed_7z(&header)).unwrap();
    let e = Table::read(&arch, None, &|| false).err();
    assert_eq!(e, Some(ArchiveError::TooBig));
    let _ = fs::remove_dir_all(&out);
}

/// What describes a packed header ends where it says, and is short; so are a coder's properties.
#[test]
fn a_description_is_short_and_ends() {
    let out = tmp("hostile-description");
    let arch = out.join("x.7z");
    let read = |packed: &[u8], header: &[u8]| {
        fs::write(&arch, sevenz_of(packed, header)).unwrap();
        Table::read(&arch, None, &|| false).map(|t| t.counts())
    };
    let damaged = Err(ArchiveError::Damaged(None));
    let inner = header((&[0], &[]), 0, &[0]);
    let size = inner.len() as u64;
    let described = [vec![0x17], streams((&[0], &[]), 0, size, &[size], false)].concat();
    assert_eq!(read(&inner, &described), Ok((0, 1)));
    let mut long = described.clone();
    long.resize(1 << 17, 0);
    assert_eq!(read(&inner, &long), damaged);
    let mut open = described.clone();
    *open.last_mut().unwrap() = 0x19;
    assert_eq!(read(&inner, &open), damaged);

    // (a method that no reader knows: only its table is read)
    for (size, opens) in [(1024, true), (1025, false)] {
        let id = [&[0x21, 0x7F][..], &num(size), &vec![7; size as usize]].concat();
        let plain = header((&[0x7F], &[]), 5, &[5]);
        let at = find(&plain, &[1, 0x7F]);
        let header = [&plain[..at], &id, &plain[at + 2..]].concat();
        let want = if opens { Ok((0, 1)) } else { damaged.clone() };
        assert_eq!(read(b"hello", &header), want, "{size}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// What 7-Zip writes when it is given nothing: a start, and no header.
#[test]
fn an_archive_of_nothing_opens_empty() {
    let out = tmp("empty-7z");
    let arch = out.join("x.7z");
    let bytes = sevenz_of(&[], &[]);
    assert_eq!(bytes.len(), 32);
    fs::write(&arch, &bytes).unwrap();
    let w = Hooked::new(&out, NOTHING);
    let table = Table::read(&arch, None, &|| false).unwrap();
    assert_eq!(table.counts(), (0, 0));
    assert_eq!(check(&arch, None, &w).unwrap().files, 0);
    let st = run(&arch, &out.join("d"), &[], None, &w).unwrap();
    assert_eq!((st.files, st.failed.len()), (0, 0));
    let mut bad = bytes;
    bad[8] ^= 1;
    fs::write(&arch, bad).unwrap();
    let e = Table::read(&arch, None, &|| false).err();
    assert_eq!(e, Some(ArchiveError::Damaged(None)));
    let _ = fs::remove_dir_all(&out);
}

/// rarchive would read a second list, and make room for it: nothing may follow the first.
#[test]
fn a_header_has_one_list_of_files() {
    let out = tmp("hostile-lists");
    let arch = out.join("x.7z");
    let one = header((&[0], &[]), 5, &[5]);
    let twice = [&one[..one.len() - 1], &declares(1_000_000)[1..]].concat();
    for header in [twice, [&one[..one.len() - 1], &[7]].concat()] {
        fs::write(&arch, sevenz_of(b"hello", &header)).unwrap();
        let e = Table::read(&arch, None, &|| false).err();
        assert_eq!(e, Some(ArchiveError::Damaged(None)));
    }
    // nor does it have two lists of their names
    let names = find(&one, &[0x11]);
    let names = &one[names..one.len() - 2];
    for (lists, opens) in [(1, true), (2, false)] {
        let end = one.len() - 2 - names.len();
        let header = [&one[..end], &names.repeat(lists), &[0, 0]].concat();
        fs::write(&arch, sevenz_of(b"hello", &header)).unwrap();
        assert_eq!(Table::read(&arch, None, &|| false).is_ok(), opens);
    }
    let _ = fs::remove_dir_all(&out);
}

/// rarchive makes the decoders behind a stream again for each coder that reads it: four times four
/// times four… And only BCJ2 reads several streams.
#[test]
fn a_stream_is_read_once() {
    let out = tmp("hostile-streams");
    let arch = out.join("x.7z");
    const BCJ2: &[u8] = &[3, 3, 1, 0x1B];
    for (id, inputs, binds, opens) in [
        (BCJ2, 4, [0, 1, 1, 2], true),
        (BCJ2, 4, [0, 1, 1, 1], false),
        (BCJ2, 5, [0, 1, 1, 2], false),
        (&[0x7F][..], 4, [0, 1, 1, 2], false),
    ] {
        let packed: Vec<u8> = (2..inputs + 2).collect();
        let block = [
            &[3, 0x10 | id.len() as u8][..],
            id,
            &[inputs, 1, 1, 0, 1, 0],
            &binds,
            &packed,
        ]
        .concat();
        let n = packed.len() as u8;
        let header = [
            &[1, 4, 6, 0, n, 9][..],
            &vec![1; n.into()],
            &[0, 7, 0x0B, 1, 0],
            &block,
            &[0x0C, 1, 1, 1, 0, 8, 0, 0],
            &[5, 1, 0x11, 5, 0, b'f', 0, 0, 0, 0, 0],
        ]
        .concat();
        fs::write(&arch, sevenz_of(&[0; 8], &header)).unwrap();
        let read = Table::read(&arch, None, &|| false).map(|t| t.counts());
        let want = match opens {
            true => Ok((0, 1)),
            false => Err(ArchiveError::Damaged(None)),
        };
        assert_eq!(read, want, "{inputs} {binds:?}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// Each AES coder has a key that is slow to make, by design, and no cancel is heard meanwhile.
/// 7-Zip has four of them at most: one for each stream of BCJ2.
#[test]
fn a_block_has_few_keys_to_make() {
    let out = tmp("hostile-keys");
    let arch = out.join("x.7z");
    const AES: &[u8] = &[6, 0xF1, 7, 1];
    // (each its own salt, and few rounds)
    let salts: Vec<[u8; 3]> = (0..5).map(|i| [0x80, 0, i]).collect();
    let coders: Vec<Coder> = salts.iter().map(|s| (AES, &s[..])).collect();
    let password = Secret::new("secret");
    let damaged = Some(ArchiveError::Damaged(None));
    for (n, opens) in [(4, true), (5, false)] {
        let block: Chain = (&coders[..n], 16, &vec![16; n]);
        let read = |header: &[u8]| {
            fs::write(&arch, sevenz_of(&[7; 16], header)).unwrap();
            Table::read(&arch, Some(&password), &|| false).err()
        };
        let plain = read(&header_of(&[block]));
        assert_eq!(plain, if opens { None } else { damaged.clone() }, "{n}");
        // (packed so, with a checksum, it is what a wrong password gives)
        let streams = chains(&[block]);
        let end = streams.len() - 2;
        let packed = [&[0x17][..], &streams[..end], &[0x0A, 1, 1, 2, 3, 4, 0, 0]].concat();
        let wrong = Some(ArchiveError::PasswordWrong);
        assert_eq!(read(&packed), if opens { wrong } else { damaged.clone() });
    }
    let _ = fs::remove_dir_all(&out);
}

/// An x86 program as 7-Zip packs it: BCJ2, which reads four streams, three of them LZMA's.
#[test]
fn a_program_packed_by_bcj2_is_read() {
    use lzma_rust2::filter::bcj2::{Bcj2Options, Bcj2Writer};
    let out = tmp("bcj2");
    // calls to a few functions, among noise
    let mut data = Vec::new();
    for (i, noise) in noise(1, 5 << 20).chunks(16).enumerate() {
        data.extend(noise);
        let to = (i as u32 % 7) * 1000;
        data.push(0xE8);
        data.extend(to.wrapping_sub(data.len() as u32 + 4).to_le_bytes());
    }
    let mut w = Bcj2Writer::new([const { Vec::new() }; 4], &Bcj2Options::default()).unwrap();
    w.write_all(&data).unwrap();
    let parts = w.finish().unwrap();
    let options = lzma_rust2::LzmaOptions::with_preset(1);
    let properties = [&[options.get_props()][..], &options.dict_size.to_le_bytes()].concat();
    let pack = |data: &[u8]| {
        let mut w = lzma_rust2::LzmaWriter::new_no_header(Vec::new(), &options, false).unwrap();
        w.write_all(data).unwrap();
        w.finish().unwrap()
    };
    let packed = [
        pack(&parts[0]),
        pack(&parts[1]),
        pack(&parts[2]),
        parts[3].clone(),
    ];
    let lzma = [&[0x23, 3, 1, 1, 5][..], &properties].concat();
    let mut header = vec![1, 4, 6, 0, 4, 9];
    packed
        .iter()
        .for_each(|p| header.extend(num(p.len() as u64)));
    header.extend([0, 7, 0x0B, 1, 0, 4, 0x14, 3, 3, 1, 0x1B, 4, 1]);
    header.extend(lzma.repeat(3));
    header.extend([0, 1, 1, 2, 2, 3]);
    header.extend([4, 5, 6, 3, 0x0C]);
    let sizes = [&data, &parts[0], &parts[1], &parts[2]];
    sizes
        .iter()
        .for_each(|d| header.extend(num(d.len() as u64)));
    header.extend([0x0A, 1]);
    header.extend(crc32fast::hash(&data).to_le_bytes());
    header.extend([0, 8, 0, 0, 5, 1, 0x11, 5, 0, b'f', 0, 0, 0, 0, 0]);
    let arch = out.join("x.7z");
    fs::write(&arch, sevenz_of(&packed.concat(), &header)).unwrap();
    let w = Hooked::new(&out, NOTHING);
    let c = check(&arch, None, &w).unwrap();
    assert_eq!((c.files, c.damaged.len()), (1, 0));
    let st = run(&arch, &out.join("d"), &[], None, &w).unwrap();
    assert_eq!((st.files, st.failed.len()), (1, 0));
    assert!(fs::read(out.join("d/f")).unwrap() == data);
    let _ = fs::remove_dir_all(&out);
}

/// An honest one: a million files, whose names take 90 MB in the header.
#[test]
fn a_million_files_with_long_names_open() {
    let out = tmp("hostile-million");
    let n = 1_000_000u32;
    let long = "un nom de fichier bien long ";
    let mut names = vec![0];
    for i in 0..n {
        let name = format!("dossier {}/{long}{i}\0", i % 1000);
        name.bytes().for_each(|b| names.extend([b, 0]));
    }
    assert!(names.len() > 90_000_000);
    let bits = vec![0xFF; n as usize / 8];
    let mut header = [
        &[1, 5][..],
        &num(n.into()),
        &[0x0E],
        &num(bits.len() as u64),
    ]
    .concat();
    header.extend(&bits);
    // (empty files, not folders)
    header.push(0x0F);
    header.extend(num(bits.len() as u64));
    header.extend(&bits);
    header.push(0x11);
    header.extend(num(names.len() as u64));
    header.extend(&names);
    header.extend([0, 0]);
    let arch = out.join("x.7z");
    fs::write(&arch, packed_7z(&header)).unwrap();
    // (both readers; the table made of it takes a minute in a debug build)
    let own = crate::own::open(&arch, Kind::SevenZ, None).unwrap();
    assert_eq!(own.unwrap().0.entries().len(), n as usize);
    let _ = fs::remove_dir_all(&out);
}

/// The header of an archive whose names are encrypted: its password is told from a wrong one, and
/// its counts are looked at too.
#[test]
fn an_encrypted_header_is_counted_too() {
    let out = tmp("hostile-encrypted");
    let arch = out.join("x.7z");
    let mut w = sevenz_rust2::ArchiveWriter::create(&arch).unwrap();
    w.set_content_methods(sz_content_methods(1, Some("juste"), false, None));
    w.set_encrypt_header(true);
    let entry = sevenz_rust2::ArchiveEntry::new_file("a.txt");
    w.push_archive_entry(entry, Some(&b"hello"[..])).unwrap();
    w.finish().unwrap();
    let read = |password: Option<&str>| {
        let password = password.map(Secret::new);
        Table::read(&arch, password.as_ref(), &|| false).map(|t| t.counts())
    };
    assert_eq!(read(Some("juste")), Ok((0, 1)));
    assert_eq!(read(None), Err(ArchiveError::PasswordNeeded));
    for wrong in 0..20 {
        let e = read(Some(&format!("faux{wrong}")));
        assert_eq!(e, Err(ArchiveError::PasswordWrong));
    }

    // the header of another archive in its place, encrypted the same way
    let mut w = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    w.set_content_methods(sz_content_methods(1, Some("juste"), false, None));
    w.set_encrypt_header(false);
    let entry = sevenz_rust2::ArchiveEntry::new_file("h");
    let mut inner = declares(3_000_000);
    inner.resize(3_100_000, 0);
    w.push_archive_entry(entry, Some(&inner[..])).unwrap();
    let made = w.finish().unwrap().into_inner();
    let at = u64::from_le_bytes(made[12..20].try_into().unwrap()) as usize + 32;
    // (its streams, up to the description of the parts, are those of a packed header)
    let described = &made[at..];
    assert_eq!(described[..2], [1, 4]);
    let parts = (0..described.len())
        .rev()
        .find(|&i| described[i] == 8 && described[i - 1] == 0)
        .unwrap();
    let streams = [&[0x17][..], &described[2..parts], &[0]].concat();
    fs::write(&arch, sevenz_of(&made[32..at], &streams)).unwrap();
    assert_eq!(read(Some("juste")), Err(ArchiveError::TooBig));
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn a_member_that_asks_for_gigabytes_is_refused() {
    let out = tmp("hostile-body");
    let huge = ArchiveError::Unsupported(Some(messages::HUGE_DICTIONARY.into()));
    let arch = out.join("x.7z");
    let w = Hooked::new(&out, NOTHING);
    for (coder, refused) in [
        ((LZMA, HUGE), true),
        ((LZMA2, &[40][..]), true),
        // (1.5 GB, and 64 MB)
        ((LZMA2, &[37]), true),
        ((LZMA2, &[28]), false),
    ] {
        let bytes = sevenz_of(&[0; 16], &header(coder, 16, &[100]));
        fs::write(&arch, bytes).unwrap();
        assert_eq!(
            Table::read(&arch, None, &|| false).unwrap().counts(),
            (0, 1)
        );
        let e = read_member(&arch, "f0", 1000, None, &|| false).err();
        assert_eq!(e.as_ref() == Some(&huge), refused, "{coder:?}: {e:?}");
        let e = check(&arch, None, &w).err();
        assert_eq!(e.as_ref() == Some(&huge), refused, "{coder:?}: {e:?}");
    }

    // the coders of one block, all together: each is within the limit; what is made up as zstd says
    // nothing of its dictionary, which has up to 128 MB
    let half: Coder = (LZMA2, &[34]);
    let model: Coder = (PPMD, &[6, 0, 0, 0, 0x30]);
    let lzma: Coder = (LZMA, &[93, 0, 0, 0, 0x30]);
    let zstd: Coder = (ZSTD, &[]);
    let small: Coder = (LZMA2, &[28]);
    for (coders, refused) in [
        (&[half; 3][..], true),
        (&[half; 2], false),
        (&[model, lzma], true),
        (&[zstd; 9], true),
        (&[zstd; 8], false),
        (&[small; 4], false),
        // (the most that Hold packs with)
        (&[(LZMA2, &[36])], false),
    ] {
        let sizes = vec![100; coders.len()];
        let header = header_of(&[(coders, 16, &sizes)]);
        fs::write(&arch, sevenz_of(&[0; 16], &header)).unwrap();
        let e = check(&arch, None, &w).err();
        assert_eq!(e.as_ref() == Some(&huge), refused, "{coders:?}: {e:?}");
        let e = read_member(&arch, "f0", 1000, None, &|| false).err();
        assert_eq!(e.as_ref() == Some(&huge), refused, "{coders:?}: {e:?}");
    }
    // a method that rarchive does not know: the other reader has the rest
    let unknown: Coder = (&[0x7F, 1, 2], &[]);
    let header = header_of(&[(&[unknown], 4, &[4]), (&[(LZMA, HUGE)], 16, &[100])]);
    fs::write(&arch, sevenz_of(&[0; 20], &header)).unwrap();
    assert_eq!(check(&arch, None, &w).err(), Some(huge.clone()));
    let e = read_member(&arch, "f1", 1000, None, &|| false).err();
    assert_eq!(e, Some(huge.clone()));
    // (refused before the destination is made)
    let none = Hooked::new(&out, NOTHING);
    let e = run(&arch, &out.join("none"), &[], None, &none).err();
    assert_eq!(e, Some(huge.clone()));
    assert!(none.wrote.lock().unwrap().is_empty() && !out.join("none").exists());

    // a zip whose first member says it is LZMA; the other one is read
    let head = [&[9, 4, 5, 0][..], HUGE, &[0; 20]].concat();
    let mut bytes = zip(&[("a", &head), ("ok.txt", b"y")], None);
    let central = find(&bytes, b"PK\x01\x02");
    for method in [8, central + 10] {
        bytes[method] = 14;
    }
    let arch = out.join("x.zip");
    fs::write(&arch, bytes).unwrap();
    let c = check(&arch, None, &w).unwrap();
    assert_eq!((c.files, &*c.damaged[0].name), (2, "a"));
    assert_eq!(c.damaged[0].message, messages::text(&huge));
    let st = run(&arch, &out.join("d"), &[], None, &w).unwrap();
    assert_eq!((st.files, st.failed.len()), (1, 1));
    let e = read_member(&arch, "a", 1 << 20, None, &|| false).err();
    assert_eq!(e, Some(huge));
    assert_eq!(
        read_member(&arch, "ok.txt", 9, None, &|| false).unwrap(),
        b"y"
    );
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn a_dictionary_is_held_against_the_free_memory() {
    use crate::own::fits;
    let (mb, gb) = (1 << 20, 1 << 30);
    for (dictionary, free, ok) in [
        (Some(64 * mb), Some(gb), true),
        (Some(600 * mb), Some(gb), false),
        (Some(gb), Some(2 * gb), true),
        (Some(gb + 1), Some(64 * gb), false),
        (Some(gb), None, true),
        // a zip member's that cannot be read beforehand
        (None, Some(7 * gb), false),
        (None, Some(8 * gb), true),
        (None, None, true),
    ] {
        assert_eq!(
            fits(dictionary, free).is_ok(),
            ok,
            "{dictionary:?} {free:?}"
        );
    }
}

/// Blocks that decode at the same time share the memory that one may take.
#[test]
fn threads_share_one_limit() {
    use crate::own::at_once;
    let (mb, gb) = (1 << 20, 1 << 30);
    for (memory, budget, free, threads) in [
        (64 * mb, 256 * mb, None, 4),
        (64 * mb, 2 * gb, None, 16),
        (gb, 2 * gb, Some(16 * gb), 1),
        (512 * mb, 2 * gb, Some(16 * gb), 2),
        // (half of what is free)
        (64 * mb, 256 * mb, Some(256 * mb), 2),
        (64 * mb, 256 * mb, Some(mb), 1),
        (mb, 2 * gb, None, 20),
        (0, 0, None, 1),
    ] {
        let n = at_once(memory, budget, free, 20);
        assert_eq!(n, threads, "{memory} {budget} {free:?}");
    }
}

// ---------------------------------------------------------------- depth

/// Every folder made is remembered: not with its whole path, which a thousand folders deep is far
/// longer than its name.
#[cfg(target_os = "linux")]
#[test]
fn deep_folders_take_little_memory() {
    if let Some(arch) = std::env::var_os(ALONE) {
        let arch = Path::new(&arch);
        let out = arch.parent().unwrap();
        let begun = peak();
        let w = Hooked::new(out, NOTHING);
        // (every file is damaged: its folders are known, and to be removed)
        let st = run(arch, &out.join("d"), &[], None, &w).unwrap();
        let took = peak() - begun;
        assert_eq!((st.files, st.failed.len()), (0, 8));
        assert!(is_empty(&out.join("d")));
        assert!(took < 16 << 20, "{} MB", took >> 20);
        return;
    }
    let out = tmp("hostile-folders-memory");
    let arch = out.join("x.zip");
    let names: Vec<String> = (0..8)
        .map(|i| format!("{i}/{}f", "abc/".repeat(980)))
        .collect();
    let items: Vec<Item> = names.iter().map(|n| (&**n, &b"precious"[..])).collect();
    let mut bytes = zip(&items, None);
    let mut at = 0;
    while let Some(i) = bytes[at..].windows(8).position(|w| w == b"precious") {
        bytes[at + i] ^= 1;
        at += i;
    }
    fs::write(&arch, bytes).unwrap();
    alone("deep_folders_take_little_memory", &arch, "folders");
    let _ = fs::remove_dir_all(&out);
}

/// A tar of `folders` nested folders with a file in the last.
fn deep(folders: usize) -> Vec<u8> {
    let name = format!("{}f", "a/".repeat(folders));
    let mut b = tar::Builder::new(Vec::new());
    let long = [name.as_bytes(), b"\0"].concat();
    let kind = tar::EntryType::GNULongName;
    b.append(&tar_header("././@LongLink", kind, long.len()), &long[..])
        .unwrap();
    b.append(&tar_header("f", tar::EntryType::Regular, 1), &b"x"[..])
        .unwrap();
    b.into_inner().unwrap()
}

#[test]
fn depth_needs_no_stack() {
    let out = tmp("hostile-deep");
    let arch = out.join("x.tar.gz");
    fs::write(&arch, gz(&deep(1000))).unwrap();
    let (a, dest) = (arch.clone(), out.join("d"));
    on_a_small_stack(move || {
        let table = Table::read(&a, None, &|| false).unwrap();
        let x = Extract {
            file: &a,
            only: &[],
            strip: "",
            dest: &dest,
            taken: &HashMap::new(),
            password: None,
            keep_free: 0,
            anyway: false,
        };
        assert_eq!(clashes(&x, &table), []);
        // (told by the reading, which stops at the first question)
        let w = Hooked::new(dest.parent().unwrap(), NOTHING);
        w.cancel.store(true, Ordering::SeqCst);
        assert_eq!(extract(&x, &table, &w), Err(ArchiveError::Cancelled));
    });
    fs::write(&arch, gz(&deep(10_000))).unwrap();
    let e = Table::read(&arch, None, &|| false).err();
    assert_eq!(e, Some(ArchiveError::Damaged(None)));
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn packing_a_deep_folder_needs_no_stack() {
    let out = tmp("hostile-pack");
    let mut dir = out.join("a");
    for _ in 0..700 {
        fs::create_dir(&dir).unwrap();
        dir.push("a");
    }
    let (from, arch) = (out.join("a"), out.join("x.tar"));
    let to = arch.clone();
    on_a_small_stack(move || {
        compress(&[from], &to, Format::Tar, 0, &mut |_| {}, &|| false).unwrap();
    });
    let table = Table::read(&arch, None, &|| false).unwrap();
    assert_eq!(table.counts(), (700, 0));
    let _ = fs::remove_dir_all(&out);
}

/// The choice of what goes where asks too: here nothing else can, the archive having changed.
#[test]
fn a_cancel_is_heard_before_the_reading() {
    let out = tmp("hostile-plan");
    let names: Vec<String> = (0..1000).map(|i| format!("d/f{i}")).collect();
    let items: Vec<Item> = names.iter().map(|n| (&**n, &b""[..])).collect();
    let arch = archive(&out.join("x.zip"), &items);
    let table = Table::read(&arch, None, &|| false).unwrap();
    fs::write(&arch, b"another").unwrap();
    let w = Hooked::new(&out, NOTHING);
    w.cancel.store(true, Ordering::SeqCst);
    let x = Extract {
        file: &arch,
        only: &[],
        strip: "",
        dest: &out.join("d"),
        taken: &HashMap::new(),
        password: None,
        keep_free: 0,
        anyway: false,
    };
    assert_eq!(extract(&x, &table, &w), Err(ArchiveError::Cancelled));
    let _ = fs::remove_dir_all(&out);
}

// ---------------------------------------------------------------- iso

/// An image of `levels` folders, each holding `twins` times the next one, the last one holding the
/// folder `last` (its number) if any. Names of 100 characters.
fn iso_of_folders(levels: usize, twins: usize, last: Option<usize>) -> Vec<u8> {
    const SECTOR: usize = 2048;
    let both32 = |x: usize| [(x as u32).to_le_bytes(), (x as u32).to_be_bytes()].concat();
    let both16 = |x: usize| [(x as u16).to_le_bytes(), (x as u16).to_be_bytes()].concat();
    let folder = |name: &[u8], number: usize| {
        let mut r = vec![0, 0];
        r.extend(both32(20 + number));
        r.extend(both32(SECTOR));
        r.extend([120, 1, 1, 0, 0, 0, 0, 2, 0, 0]);
        r.extend(both16(1));
        r.push(name.len() as u8);
        r.extend(name);
        r.resize(r.len().next_multiple_of(2), 0);
        r[0] = r.len() as u8;
        r
    };
    let mut image = vec![0; SECTOR * (21 + levels)];
    let sectors = 21 + levels;
    let volume = &mut image[16 * SECTOR..17 * SECTOR];
    volume[..7].copy_from_slice(b"\x01CD001\x01");
    volume[8..40].fill(b' ');
    volume[80..88].copy_from_slice(&both32(sectors));
    volume[120..124].copy_from_slice(&both16(1));
    volume[124..128].copy_from_slice(&both16(1));
    volume[128..132].copy_from_slice(&both16(SECTOR));
    let root = folder(&[0], 0);
    volume[156..156 + root.len()].copy_from_slice(&root);
    volume[190..813].fill(b' ');
    volume[881] = 1;
    image[17 * SECTOR..17 * SECTOR + 7].copy_from_slice(b"\xFFCD001\x01");
    for level in 0..=levels {
        let mut dir = [folder(&[0], level), folder(&[1], level.saturating_sub(1))].concat();
        let (next, twins) = match level < levels {
            true => (Some(level + 1), twins),
            false => (last, 1),
        };
        for i in 0..twins {
            let name = [b'A' + i as u8; 100];
            dir.extend(next.map_or(Vec::new(), |next| folder(&name, next)));
        }
        let at = (20 + level) * SECTOR;
        image[at..at + dir.len()].copy_from_slice(&dir);
    }
    image
}

#[test]
fn an_image_whose_folders_share_their_children_is_refused() {
    let out = tmp("hostile-iso");
    let read = |image: Vec<u8>| {
        let arch = out.join("x.iso");
        fs::write(&arch, image).unwrap();
        soon("an image", move || {
            Table::read(&arch, None, &|| false).map(|t| t.counts())
        })
    };
    assert_eq!(read(iso_of_folders(5, 1, None)), Ok((5, 0)));
    // two of the same folder, side by side, are only a waste
    assert_eq!(read(iso_of_folders(3, 2, None)), Ok((2 + 4 + 8, 0)));
    assert_eq!(read(iso_of_folders(60, 2, None)), Err(ArchiveError::TooBig));
    for above in [0, 2, 4] {
        let e = read(iso_of_folders(4, 1, Some(above))).unwrap_err();
        assert!(
            matches!(e, ArchiveError::Damaged(Some(_))),
            "{above}: {e:?}"
        );
    }
    let _ = fs::remove_dir_all(&out);
}

// ---------------------------------------------------------------- the files that are there

/// Puts a link to the folder `to` at `link`: on Windows a junction, which needs no right.
fn link(to: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    return std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([link, to])
        .output()
        .is_ok_and(|o| o.status.success());
    #[cfg(unix)]
    return std::os::unix::fs::symlink(to, link).is_ok();
}

/// The folder of a file becomes a link once it is made: what is behind it is neither replaced nor
/// removed.
#[test]
fn a_folder_that_becomes_a_link_leads_nowhere() {
    let out = tmp("hostile-swap");
    let (dest, outside) = (out.join("d"), out.join("outside"));
    let (dir, moved) = (dest.join("s"), dest.join("moved"));
    let ready = || {
        for d in [&dest, &outside] {
            let _ = fs::remove_dir_all(d);
        }
        for d in [&dir, &outside] {
            fs::create_dir_all(d).unwrap();
        }
        for name in ["a", "b"] {
            fs::write(outside.join(name), b"precious").unwrap();
        }
    };
    let swap = || fs::rename(&dir, &moved).is_ok() && link(&outside, &dir);
    let intact = |what: &str| {
        for name in ["a", "b"] {
            let there = fs::read(outside.join(name));
            assert_eq!(there.ok().as_deref(), Some(&b"precious"[..]), "{what}");
        }
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 2, "{what}");
    };
    ready();
    if !link(&outside, &out.join("probe")) {
        eprintln!("no link can be made here: not tested");
        return;
    }

    // while another file is being replaced, both being whole
    for name in ["a", "b"] {
        fs::write(dir.join(name), b"old").unwrap();
    }
    let data = noise(1, 5 << 20);
    let arch = archive(&out.join("x.tar"), &[("s/a", &data), ("s/b", &data)]);
    let swapped = AtomicBool::new(false);
    let hook = |what: &str, _: &Path| {
        if what != "replacing" || swapped.load(Ordering::SeqCst) {
            return;
        }
        let begun = Instant::now();
        let whole = || {
            let files = fs::read_dir(&dir).unwrap().flatten();
            let big = files.filter(|f| fs::metadata(f.path()).is_ok_and(|m| m.len() == 5 << 20));
            big.count() == 2
        };
        while !whole() && begun.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(100));
        swapped.store(swap(), Ordering::SeqCst);
    };
    let taken = [("s/a", Taken::Replace), ("s/b", Taken::Replace)];
    let st = run(&arch, &dest, &taken, None, &Hooked::new(&out, &hook)).unwrap();
    assert!(swapped.load(Ordering::SeqCst));
    intact("replaced");
    assert_eq!(st.failed.len() as u64 + st.files, 2, "{st:?}");
    assert!(!st.failed.is_empty());

    // while a file is written, before a cancel: ours is not the one of that name
    ready();
    let w = std::sync::OnceLock::<&Hooked>::new();
    let hook = |what: &str, _: &Path| {
        if what == "check" && fs::metadata(dir.join("a")).is_ok() && swap() {
            w.get().unwrap().cancel.store(true, Ordering::SeqCst);
        }
    };
    let hooked = Hooked::new(&out, &hook);
    let _ = w.set(&hooked);
    let e = run(&arch, &dest, &[], None, &hooked).err();
    assert_eq!(e, Some(ArchiveError::Cancelled));
    intact("cancelled");
    let _ = fs::remove_dir_all(&out);
}

/// The old file was moved away, and the new one cannot have its name: it is all there is.
#[cfg(unix)]
#[test]
fn a_new_file_stays_when_the_old_one_is_gone() {
    use std::os::unix::fs::PermissionsExt;
    let out = tmp("hostile-kept");
    let dest = out.join("d");
    fs::create_dir(&dest).unwrap();
    fs::write(dest.join("a.txt"), b"old").unwrap();
    let arch = archive(&out.join("x.zip"), &[("a.txt", b"new")]);
    let mode = |m| fs::set_permissions(&dest, fs::Permissions::from_mode(m)).unwrap();
    let hook = |what: &str, _: &Path| {
        if what == "replacing" {
            mode(0o555);
        }
    };
    let w = Hooked::new(&out, &hook);
    let st = run(&arch, &dest, &[("a.txt", Taken::Replace)], None, &w);
    mode(0o755);
    let st = st.unwrap();
    let there: Vec<_> = fs::read_dir(&dest).unwrap().flatten().collect();
    assert_eq!(there.len(), 1);
    assert_eq!(fs::read(there[0].path()).unwrap(), b"new");
    assert_eq!(*w.wrote.lock().unwrap(), [there[0].path()]);
    assert_eq!((st.files, st.renamed, &*st.failed[0].name), (1, 1, "a.txt"));
    let name = there[0].file_name().into_string().unwrap();
    assert!(st.failed[0].message.contains(&name), "{st:?}");
    assert_eq!(fs::read(out.join("bin/a.txt")).unwrap(), b"old");
    let _ = fs::remove_dir_all(&out);
}

/// Two members end up under one name: the second never takes the place of the first, which is no
/// old file. (Here by the answers given; it can also be by the way a disk compares names.)
#[test]
fn what_was_just_extracted_is_not_replaced() {
    let out = tmp("hostile-ours");
    let data = noise(1, 5 << 20);
    let arch = archive(&out.join("x.tar"), &[("a", &data), ("b", &data[1..])]);
    let dest = out.join("d");
    let w = Hooked::new(&out, NOTHING);
    let taken = [("a", Taken::As("b".into())), ("b", Taken::Replace)];
    let st = run(&arch, &dest, &taken, None, &w).unwrap();
    assert_eq!((st.files, st.renamed, st.failed.len()), (2, 1, 0));
    assert_eq!(fs::read_dir(&w.bin).unwrap().count(), 0);
    assert!(fs::read(dest.join("b")).unwrap() == data);
    assert!(fs::read(dest.join("b (2)")).unwrap() == data[1..]);
    // one that was there before is
    let st = run(&arch, &dest, &taken[1..], None, &w).unwrap();
    assert_eq!((st.files, st.renamed), (2, 0));
    assert!(fs::read(w.bin.join("b")).unwrap() == data);
    let _ = fs::remove_dir_all(&out);
}

/// Two folders whose paths have the same letters, cut in other places: the hash that the standard
/// library makes of a path is the same.
#[test]
fn folders_of_the_same_letters_are_two() {
    let out = tmp("hostile-letters");
    let s = "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqr";
    let cut = |a: usize, b: usize| format!("{}/{}/{}/f", &s[..a], &s[a..a + b], &s[a + b..]);
    let (one, two) = (cut(16, 24), cut(32, 4));
    let items: [Item; 2] = [(&one, b"1"), (&two, b"2")];
    let w = Hooked::new(&out, NOTHING);
    for name in ["x.zip", "x.7z", "x.tar"] {
        let arch = archive(&out.join(name), &items);
        let dest = out.join(format!("{name}-d"));
        let st = run(&arch, &dest, &[], None, &w).unwrap();
        assert_eq!((st.files, st.failed), (2, vec![]), "{name}");
        for (path, data) in items {
            assert_eq!(fs::read(dest.join(path)).unwrap(), data, "{name}");
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// Folders made only for a file that did not come do not stay; those of the archive do.
#[test]
fn no_empty_folder_stays_for_a_damaged_file() {
    let out = tmp("hostile-folders");
    let (bad, good) = (noise(1, 5000), noise(2, 5000));
    let items: [Item; 5] = [
        ("lost/a/b/bad", &bad),
        ("both/a/bad", &bad),
        ("both/good", &good),
        ("kept/", b""),
        ("kept/x/bad", &bad),
    ];
    let mut bytes = zip(&items, None);
    let mut at = 0;
    while let Some(i) = bytes[at..].windows(16).position(|w| *w == bad[..16]) {
        bytes[at + i] ^= 1;
        at += i;
    }
    let arch = out.join("x.zip");
    fs::write(&arch, bytes).unwrap();
    let (dest, w) = (out.join("d"), Hooked::new(&out, NOTHING));
    let st = run(&arch, &dest, &[], None, &w).unwrap();
    assert_eq!((st.files, st.failed.len()), (1, 3));
    let mut there: Vec<_> = tree(&dest).into_iter().map(|(p, _)| p).collect();
    there.sort();
    assert_eq!(there, ["both/", "both/good", "kept/"]);
    let mut told = w.wrote.lock().unwrap().clone();
    assert_eq!(told.remove(0), dest);
    assert_eq!(told.len(), 1, "{told:?}");
    // one that is not ours stays, empty or not
    let _ = fs::remove_dir_all(&dest);
    fs::create_dir_all(dest.join("lost/a")).unwrap();
    run(&arch, &dest, &[], None, &w).unwrap();
    assert!(dest.join("lost/a").is_dir() && !dest.join("lost/a/b").exists());
    let _ = fs::remove_dir_all(&out);
}

// ---------------------------------------------------------------- ZipCrypto

/// The right password of a zip with a damaged member is right, wherever the damage is.
#[test]
fn a_damaged_member_does_not_make_the_password_wrong() {
    use zip::unstable::write::FileOptionsExt;
    let out = tmp("hostile-crypto");
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .with_deprecated_encryption(b"juste")
        .unwrap();
    for i in 0..4 {
        zw.start_file(format!("f{i}"), o).unwrap();
        zw.write_all(&noise(i, 5000)).unwrap();
    }
    let good = zw.finish().unwrap().into_inner();
    let mut za = zip::ZipArchive::new(std::io::Cursor::new(&good)).unwrap();
    let starts: Vec<usize> = (0..4)
        .map(|i| za.by_index_raw(i).unwrap().data_start().unwrap() as usize)
        .collect();
    let arch = out.join("x.zip");
    let (right, wrong) = (Secret::new("juste"), Secret::new("tout à fait faux"));
    // the byte that checks the password, then one of the content
    for byte in [11, 100] {
        for bad in [0, 3] {
            let what = format!("byte {byte} of f{bad}");
            let mut bytes = good.clone();
            bytes[starts[bad] + byte] ^= 0x55;
            fs::write(&arch, bytes).unwrap();
            assert_eq!(crate::check_password(&arch, &right), Ok(()), "{what}");
            let c = check(&arch, Some(&right), &Hooked::new(&out, NOTHING)).unwrap();
            let names: Vec<_> = c.damaged.iter().map(|f| f.name.clone()).collect();
            assert_eq!(names, [format!("f{bad}")], "{what}");
            for i in 0..4 {
                let name = format!("f{i}");
                let got = read_member(&arch, &name, 9000, Some(&right), &|| false);
                match i == bad {
                    true => assert_eq!(got, Err(ArchiveError::Damaged(Some(name))), "{what}"),
                    false => assert!(got.unwrap() == noise(i as u32, 5000), "{what}"),
                }
            }
            let e = check(&arch, Some(&wrong), &Hooked::new(&out, NOTHING)).err();
            assert_eq!(e, Some(ArchiveError::PasswordWrong), "{what}");
        }
    }
    let _ = fs::remove_dir_all(&out);
}
