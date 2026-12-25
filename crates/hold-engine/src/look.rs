//! The `hold-look` thread (lot 6): Berth's settings and Windows' accent colour, read every
//! [`LOOK_EVERY`] and sent on when they change, for « Comme Berth »; and the terminals this
//! PC has, found at launch and each time the Settings window opens.
//!
//! Nothing here runs on the window thread or under the state's lock.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use hold_core::look::{BerthLook, berth_look};
use hold_core::terminal::Installed;

use crate::hub::Outside;

/// How often Berth's settings and Windows' accent are read again.
pub const LOOK_EVERY: Duration = Duration::from_secs(2);

/// What the thread found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookEvent {
    /// Berth's theme and accent (`None`: no file, or not one Berth would read) and Windows'
    /// accent colour, changed.
    Look {
        /// Berth's.
        berth: Option<BerthLook>,
        /// Windows', `(light, dark)`.
        windows_accent: Option<(String, String)>,
    },
    /// The terminals and shells, found.
    Terminals(Installed),
}

/// What was read last: Berth's file's bytes, Windows' accent.
type Seen = (Option<Vec<u8>>, Option<(String, String)>);

/// The running thread; it stops when this is dropped.
pub struct LookWatch {
    find: Sender<()>,
    /// How many asks ([`LookWatch::find_terminals`]) reached the thread (the tests).
    #[cfg(test)]
    asked: Arc<std::sync::atomic::AtomicUsize>,
}

impl LookWatch {
    /// Starts the thread on Berth's settings file `berth`.
    pub fn start(
        berth: PathBuf,
        out: Arc<dyn Outside>,
        sink: Box<dyn Fn(LookEvent) -> bool + Send>,
    ) -> Self {
        Self::start_every(berth, out, sink, LOOK_EVERY)
    }

    /// [`LookWatch::start`], a turn each `every` (the tests: a turn longer than any wait
    /// they allow shows what comes without waiting for it).
    fn start_every(
        berth: PathBuf,
        out: Arc<dyn Outside>,
        sink: Box<dyn Fn(LookEvent) -> bool + Send>,
        every: Duration,
    ) -> Self {
        let (find, asked) = mpsc::channel::<()>();
        #[cfg(test)]
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        #[cfg(test)]
        let counted = woken.clone();
        let _ = std::thread::Builder::new()
            .name("hold-look".into())
            .spawn(move || {
                let mut last: Option<Seen> = None;
                let mut terminals = true;
                loop {
                    // (`sink` gives `false` when nothing heard it, the hub not built yet: sent
                    // again at the next turn, not taken as seen)
                    if terminals {
                        terminals = !sink(LookEvent::Terminals(out.terminals()));
                    }
                    let bytes = std::fs::read(&berth).ok();
                    let accent = out.windows_accent();
                    let now = (bytes, accent);
                    if last.as_ref() != Some(&now)
                        && sink(LookEvent::Look {
                            berth: now.0.as_deref().and_then(berth_look),
                            windows_accent: now.1.clone(),
                        })
                    {
                        last = Some(now);
                    }
                    match asked.recv_timeout(every) {
                        Ok(()) => {
                            #[cfg(test)]
                            counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            terminals = true;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            });
        Self {
            find,
            #[cfg(test)]
            asked: woken,
        }
    }

    /// Finds the terminals again (the Settings window opened).
    pub fn find_terminals(&self) {
        let _ = self.find.send(());
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Mutex;
    use std::time::Instant;

    use hold_core::look::{BerthAccent, BerthTheme};
    use hold_core::messages::OpenFailure;
    use hold_core::snapshot::Snapshot;
    use hold_core::state::{AccountJob, ConnectError};

    use super::*;

    /// Windows' accent and the terminals, as a test sets them.
    #[derive(Default)]
    struct Pc {
        accent: Mutex<Option<(String, String)>>,
        found: Mutex<usize>,
    }

    impl Outside for Pc {
        fn publish(&self, _: &Snapshot) {}
        fn open(&self, _: &Path, _: bool) -> Result<(), OpenFailure> {
            Ok(())
        }
        fn quit(&self) {}
        fn is_dir(&self, _: &Path) -> bool {
            false
        }
        fn launch(&self, _: &str, _: &str, _: &Path) -> Result<(), String> {
            Ok(())
        }
        fn edit(&self, _: Option<&str>, _: &Path) -> Result<(), String> {
            Ok(())
        }
        fn connect(&self, _: &AccountJob) -> Result<bool, ConnectError> {
            Ok(false)
        }
        fn disconnect(&self) {}
        fn log(&self, _: &str) {}
        fn terminals(&self) -> Installed {
            *self.found.lock().unwrap() += 1;
            Installed {
                wt: true,
                ..Installed::default()
            }
        }
        fn windows_accent(&self) -> Option<(String, String)> {
            self.accent.lock().unwrap().clone()
        }
    }

    /// The next event, for `what`. The bound is not the behaviour's (a turn each
    /// [`LOOK_EVERY`]) but a loaded machine's: under the whole suite on Windows, the thread
    /// once gave nothing for 3 turns.
    fn next_for(rx: &mpsc::Receiver<LookEvent>, what: &str) -> LookEvent {
        let since = Instant::now();
        rx.recv_timeout(LOOK_EVERY * 15)
            .unwrap_or_else(|e| panic!("no event for {what} in {:?}: {e:?}", since.elapsed()))
    }

    fn next(rx: &mpsc::Receiver<LookEvent>) -> LookEvent {
        next_for(rx, "the next look")
    }

    #[test]
    fn berth_s_file_and_windows_accent_are_followed() {
        let dir = std::env::temp_dir().join(format!("hold-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        let _ = std::fs::remove_file(&file);
        let pc = Arc::new(Pc::default());
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let watch = LookWatch::start(
            file.clone(),
            pc.clone(),
            Box::new(move |e| tx.lock().unwrap().send(e).is_ok()),
        );
        assert!(
            matches!(next_for(&rx, "the terminals at launch"), LookEvent::Terminals(i) if i.wt)
        );
        assert_eq!(
            next_for(&rx, "the first look"),
            LookEvent::Look {
                berth: None,
                windows_accent: None
            },
            "no Berth"
        );
        std::fs::write(&file, br#"{"theme": "light", "accent": "windows"}"#).unwrap();
        *pc.accent.lock().unwrap() = Some(("#005a9e".into(), "#99ebff".into()));
        // (the thread may read one before the other is set: two events then)
        let (berth, windows_accent) = loop {
            let LookEvent::Look {
                berth,
                windows_accent,
            } = next_for(&rx, "Berth's file and Windows' accent")
            else {
                panic!("the look")
            };
            if let (Some(b), Some(a)) = (berth, windows_accent) {
                break (b, a);
            }
        };
        assert_eq!(
            (berth.theme, berth.accent),
            (BerthTheme::Light, BerthAccent::Windows)
        );
        assert_eq!(windows_accent.0, "#005a9e");
        // nothing changed: nothing sent
        assert!(rx.recv_timeout(LOOK_EVERY + LOOK_EVERY / 2).is_err());
        // the Settings window opened: the terminals are found again (no turn sends them: this
        // one comes from the ask; how soon, the next test)
        watch.find_terminals();
        assert!(matches!(
            next_for(&rx, "the terminals asked"),
            LookEvent::Terminals(_)
        ));
        assert_eq!(
            watch.asked.load(std::sync::atomic::Ordering::Relaxed),
            1,
            "the ask reached the thread"
        );
        assert_eq!(*pc.found.lock().unwrap(), 2);
        drop(watch);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The terminals asked come at once, not at the next turn: with a turn far longer than the
    /// wait allowed, an ask that only the turn's end noticed would never come in time.
    #[test]
    fn the_terminals_asked_come_without_waiting_for_the_turn() {
        let dir = std::env::temp_dir().join(format!("hold-look-asked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let turn = LOOK_EVERY * 60;
        let watch = LookWatch::start_every(
            dir.join("settings.json"),
            Arc::new(Pc::default()),
            Box::new(move |e| tx.lock().unwrap().send(e).is_ok()),
            turn,
        );
        // the first turn: the terminals, then the look; the thread then waits `turn`
        assert!(matches!(
            next_for(&rx, "the terminals at launch"),
            LookEvent::Terminals(_)
        ));
        assert!(matches!(
            next_for(&rx, "the first look"),
            LookEvent::Look { .. }
        ));
        let asked = Instant::now();
        watch.find_terminals();
        assert!(matches!(
            next_for(&rx, "the terminals asked, before the turn's end"),
            LookEvent::Terminals(_)
        ));
        assert!(asked.elapsed() < turn / 4, "came in {:?}", asked.elapsed());
        drop(watch);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The hub not built yet hears nothing: the first look and the terminals are sent again,
    /// not taken as seen (the review of PR 3, point 1).
    #[test]
    fn a_look_nobody_heard_is_sent_again() {
        let dir = std::env::temp_dir().join(format!("hold-look-again-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(&file, br#"{"theme": "dark", "accent": "sage"}"#).unwrap();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let deaf = std::sync::atomic::AtomicBool::new(true);
        let _watch = LookWatch::start(
            file.clone(),
            Arc::new(Pc::default()),
            Box::new(move |e| {
                // (the first turn: the hub is not built)
                if deaf.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    return false;
                }
                tx.lock().unwrap().send(e).is_ok()
            }),
        );
        let mut seen = (false, false);
        while !(seen.0 && seen.1) {
            match next(&rx) {
                LookEvent::Terminals(_) => seen.0 = true,
                LookEvent::Look { berth, .. } => {
                    assert!(berth.is_some(), "Berth's look");
                    seen.1 = true;
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
