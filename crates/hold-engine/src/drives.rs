//! Keeps the sidebar's drives current: read at launch, when the window comes back to the
//! foreground, and every 30 seconds, on a thread of its own (a network drive can take
//! seconds to answer).

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use hold_core::drive::Drive;

/// How often the drives are read again with nothing asking.
pub const REFRESH_EVERY: Duration = Duration::from_secs(30);

/// Where the drives are read from: Windows (`hold-win`), a fake in tests.
pub trait DriveSource: Send + Sync + 'static {
    /// The drives the sidebar shows. May block for a while: never called on the window's thread.
    fn drives(&self) -> Vec<Drive>;
}

/// Where the drives go: the state, in the app.
pub trait DrivesSink: Send + Sync + 'static {
    /// The drives now; called the first time and then only when they changed.
    fn drives(&self, drives: Vec<Drive>);
}

enum Ask {
    Now,
    Stop,
}

/// The refresher's thread. Stops when dropped.
pub struct DrivesRefresher {
    ask: Mutex<Sender<Ask>>,
    thread: Option<JoinHandle<()>>,
}

impl DrivesRefresher {
    /// Starts reading the drives at once, then every `every` and on [`refresh`](Self::refresh).
    pub fn start(source: Arc<dyn DriveSource>, sink: Arc<dyn DrivesSink>, every: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("hold-drives".into())
            .spawn(move || {
                let mut last: Option<Vec<Drive>> = None;
                loop {
                    let now = source.drives();
                    if last.as_ref() != Some(&now) {
                        sink.drives(now.clone());
                        last = Some(now);
                    }
                    match rx.recv_timeout(every) {
                        Ok(Ask::Now) | Err(RecvTimeoutError::Timeout) => {
                            // (several asks at once are one read)
                            while let Ok(ask) = rx.try_recv() {
                                if matches!(ask, Ask::Stop) {
                                    return;
                                }
                            }
                        }
                        Ok(Ask::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            })
            .ok();
        Self {
            ask: Mutex::new(tx),
            thread,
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
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hold_core::drive::DriveKind;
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
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            vec![drive('C', 10)]
        );
    }

    #[test]
    fn drives_are_read_again_on_their_own_and_told_only_when_they_change() {
        let (fake, rx, _r) = setup(Duration::from_millis(30));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(*fake.reads.lock().unwrap() >= 3, "read again every 30 ms");
        assert!(
            rx.try_recv().is_err(),
            "unchanged drives are not told again"
        );
        fake.now.lock().unwrap().push(drive('E', 5));
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap().len(), 2);
    }

    #[test]
    fn refresh_reads_at_once() {
        let (fake, rx, r) = setup(Duration::from_secs(3600));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        fake.now.lock().unwrap()[0].free = 7;
        let t = Instant::now();
        r.refresh();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap()[0].free, 7);
        assert!(t.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn dropping_the_refresher_stops_its_thread() {
        let (fake, rx, r) = setup(Duration::from_millis(10));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(r);
        let reads = *fake.reads.lock().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(*fake.reads.lock().unwrap(), reads);
    }
}
