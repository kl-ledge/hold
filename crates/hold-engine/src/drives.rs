//! Keeps the sidebar's drives and Windows folders current: read at launch, when the window
//! comes back to the foreground, and every 30 seconds, on a thread of its own (a network
//! drive can take seconds to answer).

use std::sync::mpsc::{self, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hold_core::drive::{Drive, KnownFolder};

/// How often the drives are read again with nothing asking.
pub const REFRESH_EVERY: Duration = Duration::from_secs(30);

/// Where the drives are read from: Windows (`hold-win`), a fake in tests.
pub trait DriveSource: Send + Sync + 'static {
    /// The drives the sidebar shows. May block for a while: never called on the window's thread.
    fn drives(&self) -> Vec<Drive>;

    /// The Windows folders found (Bureau, Documents…), read on the same thread as the
    /// drives. None by default.
    fn known_folders(&self) -> Vec<KnownFolder> {
        Vec::new()
    }
}

/// Where the drives go: the state, in the app.
pub trait DrivesSink: Send + Sync + 'static {
    /// The drives now; called the first time and then only when they changed.
    fn drives(&self, drives: Vec<Drive>);

    /// The Windows folders now; called the first time and then only when they changed.
    fn known_folders(&self, _folders: Vec<KnownFolder>) {}
}

enum Ask {
    Now,
    Stop,
}

/// The refresher's thread. Told to stop when dropped, and left to end on its own: a read
/// can block for seconds on an optical or removable drive, and dropping never waits for it
/// (the thread ends at its next turn, without telling the sink anything more).
pub struct DrivesRefresher {
    ask: Mutex<Sender<Ask>>,
}

impl DrivesRefresher {
    /// Starts reading the drives at once, then every `every` and on [`refresh`](Self::refresh).
    pub fn start(source: Arc<dyn DriveSource>, sink: Arc<dyn DrivesSink>, every: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("hold-drives".into())
            .spawn(move || {
                let mut last: Option<Vec<Drive>> = None;
                let mut last_folders: Option<Vec<KnownFolder>> = None;
                loop {
                    let now = source.drives();
                    let folders = source.known_folders();
                    // (asks that came in during the read are answered by it; a stop, or the
                    // refresher gone, ends the thread without telling the sink)
                    loop {
                        match rx.try_recv() {
                            Ok(Ask::Now) => {}
                            Ok(Ask::Stop) | Err(TryRecvError::Disconnected) => return,
                            Err(TryRecvError::Empty) => break,
                        }
                    }
                    if last.as_ref() != Some(&now) {
                        sink.drives(now.clone());
                        last = Some(now);
                    }
                    if last_folders.as_ref() != Some(&folders) {
                        sink.known_folders(folders.clone());
                        last_folders = Some(folders);
                    }
                    match rx.recv_timeout(every) {
                        Ok(Ask::Now) | Err(RecvTimeoutError::Timeout) => {}
                        Ok(Ask::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            });
        Self {
            ask: Mutex::new(tx),
        }
    }

    /// Reads the drives again now (the window came back to the foreground). Returns at once.
    pub fn refresh(&self) {
        let _ = self
            .ask
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(Ask::Now);
    }
}

impl Drop for DrivesRefresher {
    fn drop(&mut self) {
        let _ = self
            .ask
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(Ask::Stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hold_core::drive::DriveKind;
    use hold_core::settings::FolderId;
    use std::time::Instant;

    fn drive(letter: char, free: u64) -> Drive {
        Drive {
            root: format!(r"{letter}:\").into(),
            letter,
            label: String::new(),
            kind: DriveKind::Fixed,
            total: 1000,
            free,
            no_media: false,
            share: None,
        }
    }

    /// Drives that change when told, counting the reads.
    struct Fake {
        now: Mutex<Vec<Drive>>,
        reads: Mutex<usize>,
    }

    impl DriveSource for Fake {
        fn drives(&self) -> Vec<Drive> {
            *self.reads.lock().unwrap() += 1;
            self.now.lock().unwrap().clone()
        }
    }

    struct Sink(Mutex<mpsc::Sender<Vec<Drive>>>);

    impl DrivesSink for Sink {
        fn drives(&self, drives: Vec<Drive>) {
            let _ = self.0.lock().unwrap().send(drives);
        }
    }

    /// What another thread has at most to answer: a busy machine may keep it waiting.
    const SOON: Duration = Duration::from_secs(20);

    fn setup(every: Duration) -> (Arc<Fake>, mpsc::Receiver<Vec<Drive>>, DrivesRefresher) {
        let fake = Arc::new(Fake {
            now: Mutex::new(vec![drive('C', 10)]),
            reads: Mutex::new(0),
        });
        let (tx, rx) = mpsc::channel();
        let r = DrivesRefresher::start(fake.clone(), Arc::new(Sink(Mutex::new(tx))), every);
        (fake, rx, r)
    }

    #[test]
    fn drives_are_read_at_launch() {
        let (_, rx, _r) = setup(Duration::from_secs(3600));
        assert_eq!(rx.recv_timeout(SOON).unwrap(), vec![drive('C', 10)]);
    }

    #[test]
    fn drives_are_read_again_on_their_own_and_told_only_when_they_change() {
        let (fake, rx, _r) = setup(Duration::from_millis(30));
        rx.recv_timeout(SOON).unwrap();
        let end = Instant::now() + SOON;
        while *fake.reads.lock().unwrap() < 3 {
            assert!(Instant::now() < end, "read again every 30 ms");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            rx.try_recv().is_err(),
            "unchanged drives are not told again"
        );
        fake.now.lock().unwrap().push(drive('E', 5));
        assert_eq!(rx.recv_timeout(SOON).unwrap().len(), 2);
    }

    #[test]
    fn refresh_reads_at_once() {
        let (fake, rx, r) = setup(Duration::from_secs(3600));
        rx.recv_timeout(SOON).unwrap();
        fake.now.lock().unwrap()[0].free = 7;
        // (by itself, it would come in an hour)
        r.refresh();
        assert_eq!(rx.recv_timeout(SOON).unwrap()[0].free, 7);
    }

    #[test]
    fn dropping_the_refresher_stops_its_thread() {
        let (_, rx, r) = setup(Duration::from_millis(10));
        rx.recv_timeout(SOON).unwrap();
        drop(r);
        // (the thread held the other end)
        assert_eq!(rx.recv_timeout(SOON), Err(RecvTimeoutError::Disconnected));
    }

    /// Drives and Windows folders, each told to its own channel.
    struct Folders {
        now: Mutex<Vec<KnownFolder>>,
        reads: Mutex<usize>,
    }

    impl DriveSource for Folders {
        fn drives(&self) -> Vec<Drive> {
            vec![drive('C', 10)]
        }

        fn known_folders(&self) -> Vec<KnownFolder> {
            *self.reads.lock().unwrap() += 1;
            self.now.lock().unwrap().clone()
        }
    }

    struct Both {
        drives: Mutex<mpsc::Sender<Vec<Drive>>>,
        folders: Mutex<mpsc::Sender<Vec<KnownFolder>>>,
    }

    impl DrivesSink for Both {
        fn drives(&self, drives: Vec<Drive>) {
            let _ = self.drives.lock().unwrap().send(drives);
        }

        fn known_folders(&self, folders: Vec<KnownFolder>) {
            let _ = self.folders.lock().unwrap().send(folders);
        }
    }

    fn desktop(path: &str) -> KnownFolder {
        KnownFolder {
            id: FolderId::Desktop,
            path: path.into(),
        }
    }

    #[test]
    fn windows_folders_are_read_with_the_drives_and_told_only_when_they_change() {
        let source = Arc::new(Folders {
            now: Mutex::new(vec![desktop(r"C:\Users\me\Desktop")]),
            reads: Mutex::new(0),
        });
        let (dtx, drx) = mpsc::channel();
        let (ftx, frx) = mpsc::channel();
        let _r = DrivesRefresher::start(
            source.clone(),
            Arc::new(Both {
                drives: Mutex::new(dtx),
                folders: Mutex::new(ftx),
            }),
            Duration::from_millis(30),
        );
        assert_eq!(drx.recv_timeout(SOON).unwrap(), vec![drive('C', 10)]);
        assert_eq!(
            frx.recv_timeout(SOON).unwrap(),
            vec![desktop(r"C:\Users\me\Desktop")]
        );
        let end = Instant::now() + SOON;
        while *source.reads.lock().unwrap() < 3 {
            assert!(Instant::now() < end, "read again every 30 ms");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            frx.try_recv().is_err(),
            "unchanged folders are not told again"
        );
        // (the Desktop moved to OneDrive: the drives did not change)
        *source.now.lock().unwrap() = vec![desktop(r"C:\Users\me\OneDrive\Desktop")];
        assert_eq!(
            frx.recv_timeout(SOON).unwrap(),
            vec![desktop(r"C:\Users\me\OneDrive\Desktop")]
        );
        assert!(drx.try_recv().is_err(), "the drives are not told again");
    }

    #[test]
    fn a_source_without_folders_tells_none() {
        // (the default methods: a source and a sink that know nothing of the folders)
        let (_, rx, _r) = setup(Duration::from_secs(3600));
        rx.recv_timeout(SOON).unwrap();
    }

    /// A drive that blocks (an optical drive spinning up) until told: dropping does not wait for it.
    struct Blocked(mpsc::Sender<()>, Mutex<mpsc::Receiver<()>>);

    impl DriveSource for Blocked {
        fn drives(&self) -> Vec<Drive> {
            let _ = self.0.send(());
            let _ = self.1.lock().unwrap().recv_timeout(SOON * 3);
            Vec::new()
        }
    }

    #[test]
    fn dropping_does_not_wait_for_a_blocked_drive() {
        let (tx, rx) = mpsc::channel();
        let (asked, reading) = mpsc::channel();
        let (free, blocked) = mpsc::channel();
        let r = DrivesRefresher::start(
            Arc::new(Blocked(asked, Mutex::new(blocked))),
            Arc::new(Sink(Mutex::new(tx))),
            REFRESH_EVERY,
        );
        reading.recv_timeout(SOON).unwrap();
        let t = Instant::now();
        drop(r);
        assert!(t.elapsed() < SOON, "took {:?}", t.elapsed());
        free.send(()).unwrap();
        assert_eq!(
            rx.recv_timeout(SOON),
            Err(RecvTimeoutError::Disconnected),
            "nothing told after the drop"
        );
    }
}
