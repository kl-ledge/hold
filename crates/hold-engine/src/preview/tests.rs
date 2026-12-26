//! The service with a fake source, a clock moved by hand and its steps run by the test.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Barrier, Weak};

use hold_core::entry::{Entry, EntryKind};

use super::*;

/// Long enough for any machine; a test that passes never waits for it.
const SOON: Duration = Duration::from_secs(20);

type Told = (u64, Content, Vec<[String; 2]>);

struct Sink(Mutex<Sender<Told>>);

impl PreviewSink for Sink {
    fn preview(&self, token: ViewToken, content: Content, facts: Vec<[String; 2]>) {
        let _ = lock(&self.0).send((token.0, content, facts));
    }

    /// (as a fact of its own)
    fn locked(&self, token: ViewToken, wrong: bool) {
        let fact = ["locked".to_string(), wrong.to_string()];
        let _ = lock(&self.0).send((token.0, Content::Reading, vec![fact]));
    }
}

/// An open PDF: `_alive` tells when it is freed, which waits for `closing` if there is one.
struct FakePdf {
    _alive: Arc<()>,
    closing: Mutex<Option<Receiver<()>>>,
}

impl Drop for FakePdf {
    fn drop(&mut self) {
        if let Some(gate) = lock(&self.closing).take() {
            let _ = gate.recv_timeout(SOON);
        }
    }
}

/// Reads by name: `bloqué…` waits for its gate, `parti` fails, `x.png` is an image, `x.pdf`
/// a PDF of 100 pages, `panique` panics, anything else is a text, its own name.
struct Source {
    started: Mutex<Sender<String>>,
    gates: Mutex<HashMap<String, Receiver<()>>>,
    /// The names whose reading was seen cancelled once it went on.
    cancelled: Mutex<Vec<String>>,
    /// Alive as long as what was read last holds it.
    alive: Mutex<Weak<()>>,
    /// Holds the closing of the next PDF read.
    closing: Mutex<Option<Receiver<()>>>,
    pages: Mutex<Vec<(u32, u32)>>,
    /// Holds each page drawn: a pass to start, a pass to end.
    page_gate: Mutex<Option<Arc<Barrier>>>,
    reads: AtomicUsize,
}

impl PreviewSource for Source {
    fn load(&self, job: &PreviewJob, cancelled: &(dyn Fn() -> bool + Sync)) -> Loaded {
        let name = job.entry.name.to_string();
        self.reads.fetch_add(1, Ordering::SeqCst);
        let gate = lock(&self.gates).remove(&name);
        let _ = lock(&self.started).send(name.clone());
        if let Some(gate) = gate {
            let _ = gate.recv();
            if cancelled() {
                lock(&self.cancelled).push(name.clone());
            }
        }
        let alive = Arc::new(());
        match name.as_str() {
            "secret" => Loaded::locked(false),
            "parti" => Loaded::failed("Impossible de lire ce fichier : introuvable."),
            "panique" => panic!("a source that panics (expected in this test)"),
            "x.png" => Loaded {
                bytes: Some(("image/png", Arc::from(&b"PNG"[..]))),
                ..Loaded::new(Content::Image {
                    width: None,
                    height: None,
                })
            },
            "x.mp4" | "lent.mp4" | "muet.mp4" => Loaded {
                media: Some(MediaFile {
                    path: job.path.clone(),
                    len: MP4_LEN,
                    mime: "video/mp4",
                }),
                ..Loaded::new(Content::Media {
                    mime: "video/mp4".into(),
                    video: true,
                })
            },
            "x.pdf" => {
                *lock(&self.alive) = Arc::downgrade(&alive);
                Loaded {
                    facts: vec![["Pages".into(), "100".into()]],
                    pdf: Some(Box::new(FakePdf {
                        _alive: alive,
                        closing: Mutex::new(lock(&self.closing).take()),
                    })),
                    ..Loaded::new(Content::Pdf {
                        pages: vec![[10.0, 20.0]; 100],
                    })
                }
            }
            _ => Loaded {
                text: Some(name.into()),
                ..Loaded::new(Content::Text { note: None })
            },
        }
    }

    fn page(&self, doc: &Loaded, page: u32, width: u32) -> Option<Vec<u8>> {
        let FakePdf { .. } = doc.pdf.as_ref()?.downcast_ref()?;
        lock(&self.pages).push((page, width));
        let gate = lock(&self.page_gate).clone();
        if let Some(gate) = gate {
            gate.wait();
            gate.wait();
        }
        Some(vec![page as u8, width as u8])
    }

    /// The byte at `n` is `n % 251`; `lent.mp4` waits for its gate, `muet.mp4` does not answer.
    fn chunk(&self, file: &MediaFile, start: u64, len: u64) -> Option<Vec<u8>> {
        let name = file.path.file_name()?.to_string_lossy().to_string();
        let gate = lock(&self.gates).remove(&format!("piece {name}"));
        if let Some(gate) = gate {
            let _ = gate.recv();
        }
        (name != "muet.mp4").then(|| (start..start + len).map(|n| (n % 251) as u8).collect())
    }
}

/// The size of the fake videos.
const MP4_LEN: u64 = 3_000_000;

struct Rig {
    previews: Previews,
    source: Arc<Source>,
    started: Receiver<String>,
    told: Receiver<Told>,
    clock: Arc<Mutex<Instant>>,
}

fn rig() -> Rig {
    let (tx, started) = mpsc::channel();
    let source = Arc::new(Source {
        started: Mutex::new(tx),
        gates: Mutex::default(),
        cancelled: Mutex::default(),
        alive: Mutex::default(),
        closing: Mutex::default(),
        pages: Mutex::default(),
        page_gate: Mutex::default(),
        reads: AtomicUsize::new(0),
    });
    let (tx, told) = mpsc::channel();
    let clock = Arc::new(Mutex::new(Instant::now()));
    let time = clock.clone();
    Rig {
        previews: Previews {
            shared: Shared::new(
                source.clone(),
                Arc::new(Sink(Mutex::new(tx))),
                Box::new(move || *lock(&time)),
            ),
        },
        source,
        started,
        told,
        clock,
    }
}

fn job(token: u64, name: &str) -> PreviewJob {
    PreviewJob {
        token: ViewToken(token),
        path: PathBuf::from("/d").join(name),
        entry: Entry::new(name, EntryKind::File, 1, 0, 0),
        member: None,
        limit: u64::MAX,
        encoding: None,
    }
}

impl Rig {
    /// Lets `ms` pass and does what is then due.
    fn after(&self, ms: u64) {
        *lock(&self.clock) += Duration::from_millis(ms);
        self.previews.shared.step();
    }

    /// The reading of `name` will wait for the sender given back (or its drop).
    fn hold(&self, name: &str) -> Sender<()> {
        let (tx, rx) = mpsc::channel();
        lock(&self.source.gates).insert(name.into(), rx);
        tx
    }

    fn told(&self) -> Told {
        self.told.recv_timeout(SOON).expect("told in time")
    }

    /// Asks for `name`, waits until it is shown.
    fn show(&self, token: u64, name: &str) -> Content {
        self.previews.show(Some(job(token, name)));
        self.after(80);
        let (t, content, _) = self.told();
        assert_eq!(t, token);
        content
    }

    fn threads(&self) -> usize {
        lock(&self.previews.shared.state).threads
    }

    /// Waits until no thread of the service is left.
    fn idle(&self) {
        self.idle_but(0);
    }

    /// Waits until only `stuck` threads of the service are left.
    fn idle_but(&self, stuck: usize) {
        let end = Instant::now() + SOON;
        while self.threads() > stuck {
            assert!(Instant::now() < end, "threads left");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn image(&self, token: u64) -> Option<Picture> {
        let (tx, rx) = mpsc::channel();
        self.previews.image(ViewToken(token), respond(tx));
        self.previews.shared.step();
        rx.recv_timeout(SOON).expect("answered")
    }

    /// Asks for a page; its answer comes once steps and threads have done their work.
    fn ask_page(&self, token: u64, page: u32, width: u32) -> Receiver<Option<Picture>> {
        let (tx, rx) = mpsc::channel();
        self.previews
            .page(ViewToken(token), page, width, respond(tx));
        rx
    }

    fn page(&self, token: u64, page: u32, width: u32) -> Option<Picture> {
        let rx = self.ask_page(token, page, width);
        self.previews.shared.step();
        let got = rx.recv_timeout(SOON).expect("answered");
        self.idle();
        got
    }
}

impl Rig {
    /// Asks for a piece of what `token` shows; its answer comes from a thread of its own.
    fn ask_piece(&self, token: u64, range: Option<&str>) -> Receiver<Option<MediaAnswer>> {
        let (tx, rx) = mpsc::channel();
        let respond: MediaRespond = Box::new(move |a| {
            let _ = tx.send(a);
        });
        self.previews.media(ViewToken(token), range, respond);
        rx
    }

    /// Waits until the reading held by `name` has started.
    fn gate_taken(&self, name: &str) {
        let end = Instant::now() + SOON;
        while lock(&self.source.gates).contains_key(name) {
            assert!(Instant::now() < end, "not started");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// A piece asked with no thread free: answered on the caller's thread.
    fn piece_now(&self, token: u64) -> Option<MediaAnswer> {
        self.ask_piece(token, None)
            .try_recv()
            .expect("answered at once")
    }

    fn piece(&self, token: u64, range: Option<&str>) -> Option<MediaAnswer> {
        let got = self
            .ask_piece(token, range)
            .recv_timeout(SOON)
            .expect("answered");
        self.idle();
        got
    }
}

fn part(start: u64, len: u64) -> Option<MediaAnswer> {
    Some(MediaAnswer::Part {
        mime: "video/mp4",
        start,
        total: MP4_LEN,
        bytes: (start..start + len).map(|n| (n % 251) as u8).collect(),
    })
}

fn respond(tx: Sender<Option<Picture>>) -> Respond {
    Box::new(move |p| {
        let _ = tx.send(p);
    })
}

#[test]
fn burst_reads_only_the_last() {
    let r = rig();
    for n in 1..=1000 {
        r.previews.show(Some(job(n, &format!("f{n}"))));
        r.after(79);
    }
    assert_eq!(r.source.reads.load(Ordering::SeqCst), 0, "never at rest");
    r.after(1);
    let (token, content, _) = r.told();
    assert_eq!((token, content), (1000, Content::Text { note: None }));
    assert_eq!(
        r.previews.text(ViewToken(1000)).as_deref(),
        Some("f1000"),
        "served as soon as it is told"
    );
    r.after(10_000);
    r.idle();
    assert_eq!(r.source.reads.load(Ordering::SeqCst), 1);
    assert!(r.told.try_recv().is_err(), "told once");
}

#[test]
fn an_older_request_that_comes_late_is_dropped() {
    let r = rig();
    r.previews.show(Some(job(5, "neuf")));
    r.previews.show(Some(job(4, "vieux")));
    r.after(80);
    assert_eq!(r.told().0, 5);
    r.previews.show(None);
    r.previews.show(Some(job(3, "vieux")));
    r.after(1000);
    r.idle();
    assert!(r.told.try_recv().is_err());
    assert_eq!(r.source.reads.load(Ordering::SeqCst), 1);
}

#[test]
fn reading_shows_after_300_ms_only() {
    let r = rig();
    r.show(1, "avant");
    let gate = r.hold("bloqué");
    r.previews.show(Some(job(2, "bloqué")));
    r.after(80);
    r.after(299);
    assert!(r.told.try_recv().is_err(), "the previous content stays");
    assert_eq!(r.previews.text(ViewToken(1)).as_deref(), Some("avant"));
    r.after(1);
    assert_eq!(r.told(), (2, Content::Reading, vec![]));
    assert_eq!(r.previews.text(ViewToken(1)), None, "it is shown no more");
    r.after(1000);
    assert!(r.told.try_recv().is_err(), "said once");
    drop(gate);
    assert_eq!(r.told().1, Content::Text { note: None });
    // a quick one never says it
    r.show(3, "vite");
    r.after(1000);
    assert!(r.told.try_recv().is_err());
}

#[test]
fn a_stuck_read_does_not_hold_the_next() {
    let r = rig();
    let gate = r.hold("bloqué");
    r.previews.show(Some(job(1, "bloqué")));
    r.after(80);
    assert_eq!(r.started.recv_timeout(SOON).unwrap(), "bloqué");
    r.show(2, "suivant");
    // the stuck one comes back at last: it was cancelled, and nothing of it shows
    drop(gate);
    r.idle();
    assert_eq!(*lock(&r.source.cancelled), ["bloqué"]);
    assert!(r.told.try_recv().is_err());
    assert_eq!(r.previews.text(ViewToken(1)), None);
    assert_eq!(r.previews.text(ViewToken(2)).as_deref(), Some("suivant"));
}

#[test]
fn stuck_threads_are_capped() {
    let r = rig();
    let mut gates = Vec::new();
    for n in 1..=MAX_THREADS as u64 {
        let name = format!("bloqué{n}");
        gates.push(r.hold(&name));
        r.previews.show(Some(job(n, &name)));
        r.after(80);
        r.started.recv_timeout(SOON).unwrap();
    }
    let last = MAX_THREADS as u64 + 1;
    r.previews.show(Some(job(last, "attend")));
    r.after(80);
    assert_eq!(r.threads(), MAX_THREADS);
    assert_eq!(r.source.reads.load(Ordering::SeqCst), MAX_THREADS);
    r.after(300);
    assert_eq!(r.told(), (last, Content::Reading, vec![]));
    // one thread ends: the last request takes its place
    gates.pop();
    let end = Instant::now() + SOON;
    while r.threads() == MAX_THREADS {
        assert!(Instant::now() < end, "its thread ends");
        std::thread::sleep(Duration::from_millis(1));
    }
    r.after(0);
    assert_eq!(r.told(), (last, Content::Text { note: None }, vec![]));
    gates.clear();
    r.idle();
}

#[test]
fn gone_file_replaces_the_old_content() {
    let r = rig();
    r.show(1, "x.pdf");
    let alive = lock(&r.source.alive).clone();
    assert!(alive.upgrade().is_some());
    let message = "Impossible de lire ce fichier : introuvable.".to_string();
    assert_eq!(r.show(2, "parti"), Content::Failed { message });
    r.after(0);
    r.idle();
    assert!(alive.upgrade().is_none(), "the old content is freed");
    assert_eq!(r.page(1, 0, 100), None);
}

#[test]
fn a_source_that_panics_is_a_failure() {
    let r = rig();
    assert!(matches!(r.show(1, "panique"), Content::Failed { .. }));
    r.idle();
}

#[test]
fn old_token_is_refused() {
    let r = rig();
    assert_eq!(r.image(1), None, "nothing is shown");
    r.show(1, "x.png");
    let png = Picture {
        mime: "image/png",
        bytes: Arc::from(&b"PNG"[..]),
    };
    assert_eq!(r.image(1), Some(png.clone()));
    // another one is asked: the old one is still the content shown
    let gate = r.hold("bloqué");
    r.previews.show(Some(job(2, "bloqué")));
    r.after(80);
    assert_eq!(r.image(1), Some(png));
    assert_eq!(r.image(2), None, "not read yet");
    drop(gate);
    assert_eq!(r.told().0, 2);
    assert_eq!(r.image(1), None);
    assert_eq!(r.previews.text(ViewToken(1)), None);
    assert_eq!(r.previews.text(ViewToken(3)), None);
    // each kind is served in its own way only
    assert_eq!(r.image(2), None);
    assert_eq!(r.page(2, 0, 100), None);
}

#[test]
fn stop_frees_the_content() {
    let r = rig();
    r.show(1, "x.pdf");
    r.idle();
    assert!(r.page(1, 0, 100).is_some());
    let alive = lock(&r.source.alive).clone();
    r.previews.show(None);
    assert!(
        alive.upgrade().is_some(),
        "freed by the service's thread, not by the caller's"
    );
    r.after(0);
    r.idle();
    assert!(alive.upgrade().is_none());
    assert_eq!(r.page(1, 0, 100), None);
    // a reading under way when it stops is thrown away
    let gate = r.hold("bloqué");
    r.previews.show(Some(job(2, "bloqué")));
    r.after(80);
    r.started.recv_timeout(SOON).unwrap();
    r.previews.show(None);
    drop(gate);
    r.idle();
    r.after(1000);
    assert!(r.told.try_recv().is_err());
    assert_eq!(r.previews.text(ViewToken(2)), None);
}

/// Closing a file on a dead share may never end.
#[test]
fn a_pdf_stuck_as_it_closes_does_not_hold_the_next_preview() {
    let r = rig();
    let (close, gate) = mpsc::channel();
    *lock(&r.source.closing) = Some(gate);
    r.show(1, "x.pdf");
    r.idle();
    let alive = lock(&r.source.alive).clone();
    r.previews.show(None);
    r.after(0);
    assert!(alive.upgrade().is_some(), "still closing, the step is over");
    assert_eq!(r.threads(), 1, "counted with the threads that may be stuck");
    r.show(2, "suivant");
    close.send(()).unwrap();
    r.idle();
    assert!(alive.upgrade().is_none());
}

#[test]
fn one_thread_closes_the_pdfs_shown_no_more() {
    let r = rig();
    let closes: Vec<_> = (1..=2)
        .map(|token| {
            let (close, gate) = mpsc::channel();
            *lock(&r.source.closing) = Some(gate);
            r.show(token, "x.pdf");
            r.idle_but(token as usize - 1);
            // (under one lock: the closing thread cannot have started its work)
            let shared = &r.previews.shared;
            let mut s = lock(&shared.state);
            s.retire_shown();
            let before = s.threads;
            shared.start_closing(&mut s);
            let now = *lock(&r.clock);
            assert_eq!(s.due(now), None, "nothing more to do meanwhile");
            shared.start_closing(&mut s);
            assert_eq!(s.threads, before + 1);
            drop(s);
            // it takes the PDF, and is stuck closing it: the next one gets a thread
            let end = Instant::now() + SOON;
            while !lock(&shared.state).gone_pdfs.is_empty() {
                assert!(Instant::now() < end, "taken");
                std::thread::sleep(Duration::from_millis(1));
            }
            close
        })
        .collect();
    assert_eq!(r.threads(), 2, "one stuck thread a PDF");
    drop(closes);
    r.idle();
}

#[test]
fn eight_pages_kept() {
    let r = rig();
    r.show(1, "x.pdf");
    r.idle();
    for n in 0..8 {
        let got = r.page(1, n, 100).unwrap();
        assert_eq!(
            (got.mime, &got.bytes[..]),
            ("image/png", &[n as u8, 100][..])
        );
    }
    // kept: not drawn again, and page 0 is now the newest
    r.page(1, 0, 100).unwrap();
    assert_eq!(lock(&r.source.pages).len(), 8);
    // a ninth: page 1 goes
    r.page(1, 8, 100).unwrap();
    r.page(1, 0, 100).unwrap();
    assert_eq!(lock(&r.source.pages).len(), 9);
    r.page(1, 1, 100).unwrap();
    assert_eq!(lock(&r.source.pages).len(), 10);
    // another width is another picture
    r.page(1, 1, 200).unwrap();
    assert_eq!(lock(&r.source.pages).last(), Some(&(1, 200)));
    let kept = lock(&r.previews.shared.state)
        .shown
        .as_ref()
        .map(|s| s.pages.len());
    assert_eq!(kept, Some(PAGES_KEPT));
    assert_eq!(r.page(1, 100, 100), None, "no such page");
}

#[test]
fn the_newest_page_is_drawn_first_and_too_many_waiting_are_dropped() {
    let r = rig();
    r.show(1, "x.pdf");
    r.idle();
    let gate = Arc::new(Barrier::new(2));
    *lock(&r.source.page_gate) = Some(gate.clone());
    let first = r.ask_page(1, 0, 100);
    r.after(0);
    gate.wait(); // page 0 is being drawn
    let asked: Vec<_> = (1..=PAGES_WAITING as u32 + 1)
        .map(|n| r.ask_page(1, n, 100))
        .collect();
    r.after(0);
    assert_eq!(r.threads(), 1, "one page at a time");
    assert_eq!(asked[0].recv_timeout(SOON).unwrap(), None, "the oldest");
    *lock(&r.source.page_gate) = None;
    gate.wait();
    assert!(first.recv_timeout(SOON).unwrap().is_some());
    for a in &asked[1..] {
        assert!(a.recv_timeout(SOON).unwrap().is_some());
    }
    let newest_first = (2..=PAGES_WAITING as u32 + 1).rev().map(|n| (n, 100));
    assert!(lock(&r.source.pages)[1..].iter().copied().eq(newest_first));
}

#[test]
fn a_page_being_drawn_when_the_preview_changes_is_refused() {
    let r = rig();
    r.show(1, "x.pdf");
    r.idle();
    let gate = Arc::new(Barrier::new(2));
    *lock(&r.source.page_gate) = Some(gate.clone());
    let (waiting, drawn) = (r.ask_page(1, 0, 100), r.ask_page(1, 1, 100));
    r.after(0);
    gate.wait(); // page 1, the newest, is being drawn
    r.previews.show(None);
    r.after(0);
    assert_eq!(waiting.recv_timeout(SOON).unwrap(), None);
    // the stuck page does not hold the next preview
    r.show(2, "suivant");
    *lock(&r.source.page_gate) = None;
    gate.wait();
    assert_eq!(drawn.recv_timeout(SOON).unwrap(), None);
    r.idle();
    assert!(lock(&r.source.alive).upgrade().is_none());
}

/// The service with its own thread and the real clock.
#[test]
fn the_service_runs_on_its_own() {
    let r = rig();
    let previews = Previews::new(r.source.clone(), r.previews.shared.sink.clone());
    previews.show(Some(job(1, "x.png")));
    assert_eq!(r.told().0, 1);
    let (tx, rx) = mpsc::channel();
    let caller = std::thread::current().id();
    previews.image(
        ViewToken(1),
        Box::new(move |p| {
            let _ = tx.send((p.is_some(), std::thread::current().id()));
        }),
    );
    let (there, on) = rx.recv_timeout(SOON).unwrap();
    assert!(there && on != caller, "answered off the caller's thread");
    let shared = Arc::downgrade(&previews.shared);
    drop(previews);
    let end = Instant::now() + SOON;
    while shared.upgrade().is_some() {
        assert!(Instant::now() < end, "its thread ends with it");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The app's sink holds the hub for the time of its call: the last one to let it go drops the
/// service from inside the call, under the service's lock.
#[test]
fn the_service_may_be_dropped_from_its_sink() {
    #[derive(Default)]
    struct Last(Mutex<Option<Previews>>, Mutex<Option<Sender<()>>>);
    impl PreviewSink for Last {
        fn locked(&self, _: ViewToken, _: bool) {}

        fn preview(&self, _: ViewToken, _: Content, _: Vec<[String; 2]>) {
            drop(lock(&self.0).take());
            let _ = lock(&self.1).take().map(|dropped| dropped.send(()));
        }
    }
    let (tx, dropped) = mpsc::channel();
    let sink = Arc::new(Last(Mutex::default(), Mutex::new(Some(tx))));
    let previews = Previews::new(rig().source, sink.clone());
    let shared = Arc::downgrade(&previews.shared);
    let mut held = lock(&sink.0);
    previews.show(Some(job(1, "a")));
    *held = Some(previews);
    drop(held);
    dropped.recv_timeout(SOON).expect("not stuck");
    let end = Instant::now() + SOON;
    while shared.upgrade().is_some() {
        assert!(Instant::now() < end, "its threads end");
        std::thread::sleep(Duration::from_millis(1));
    }
}

// ---- PDFs ----------------------------------------------------------------------------

fn pdf(name: &str, size: u64) -> FileId {
    FileId {
        path: PathBuf::from(name),
        size,
        modified_ms: 0,
    }
}

#[test]
fn a_pdf_given_up_is_never_opened_again() {
    let gate = PdfGate::default();
    let turn = gate.enter(pdf("a", 1), &|| false, &|| false).ok().unwrap();
    turn.give_up("trop long");
    let again = gate.enter(pdf("a", 1), &|| false, &|| false).err();
    assert_eq!(again, Some(Refused::Because("trop long".into())));
    // changed since, or another one: opened
    assert!(gate.enter(pdf("a", 2), &|| false, &|| false).is_ok());
    assert!(gate.enter(pdf("b", 1), &|| false, &|| false).is_ok());
}

#[test]
fn no_pdf_opens_while_a_given_up_one_lives() {
    let gate = PdfGate::default();
    let refused = gate.enter(pdf("b", 1), &|| false, &|| true).err();
    let blocked = Refused::Because(messages::PDF_BLOCKED.into());
    assert_eq!(refused, Some(blocked));
    // it was not tried: it opens once the other one is over
    assert!(gate.enter(pdf("b", 1), &|| false, &|| false).is_ok());
}

#[test]
fn pdfs_open_one_at_a_time() {
    let gate = PdfGate::default();
    let first = gate.enter(pdf("a", 1), &|| false, &|| false).ok().unwrap();
    // the preview goes elsewhere while the second one waits
    let cancelled = gate.enter(pdf("b", 1), &|| true, &|| false).err();
    assert_eq!(cancelled, Some(Refused::Cancelled));
    // the first is given up and lives on: the one waiting is refused
    let alive = AtomicBool::new(false);
    std::thread::scope(|s| {
        let (asked, waiting) = mpsc::channel();
        let (gate, alive) = (&gate, &alive);
        let second = s.spawn(move || {
            let polled = || {
                let _ = asked.send(());
                false
            };
            gate.enter(pdf("b", 1), &polled, &|| alive.load(Ordering::SeqCst))
                .err()
        });
        waiting.recv_timeout(SOON).unwrap();
        alive.store(true, Ordering::SeqCst);
        first.give_up("trop long");
        let blocked = Refused::Because(messages::PDF_BLOCKED.into());
        assert_eq!(second.join().unwrap(), Some(blocked));
    });
}

/// The state is told that a password is needed before it is told what to show meanwhile.
#[test]
fn a_locked_member_says_so_first() {
    let r = rig();
    r.previews.show(Some(job(1, "secret")));
    r.after(80);
    let (token, _, facts) = r.told.recv_timeout(SOON).unwrap();
    assert_eq!((token, &facts[0][0][..]), (1, "locked"));
    let (_, content, _) = r.told.recv_timeout(SOON).unwrap();
    let line = Some("Protégé par un mot de passe.".to_string());
    assert_eq!(content, Content::Info { line });
}

#[test]
fn a_video_is_served_by_pieces() {
    let r = rig();
    assert!(matches!(
        r.show(1, "x.mp4"),
        Content::Media { video: true, .. }
    ));
    assert_eq!(r.piece(1, None), part(0, CHUNK), "no range: from the start");
    assert_eq!(r.piece(1, Some("bytes=0-")), part(0, CHUNK));
    assert_eq!(r.piece(1, Some("bytes=1000-1999")), part(1000, 1000));
    let end = format!("bytes={}-", MP4_LEN - 10);
    assert_eq!(r.piece(1, Some(&end)), part(MP4_LEN - 10, 10));
    let past = format!("bytes={MP4_LEN}-");
    let refused = Some(MediaAnswer::Unsatisfiable { total: MP4_LEN });
    assert_eq!(r.piece(1, Some(&past)), refused);
    assert_eq!(r.piece(1, Some("bytes=9-1")), refused);
}

#[test]
fn a_piece_of_another_content_is_refused() {
    let r = rig();
    r.show(1, "texte");
    assert_eq!(r.piece(1, None), None, "a text has no piece");
    r.show(2, "x.mp4");
    assert_eq!(r.piece(1, None), None, "an old token");
    assert_eq!(r.piece(3, None), None, "a token to come");
    assert_eq!(r.image(2), None, "a video without a cover");
}

#[test]
fn a_file_that_does_not_answer_is_a_404() {
    let r = rig();
    r.show(1, "muet.mp4");
    assert_eq!(r.piece(1, Some("bytes=0-")), None);
}

#[test]
fn a_piece_stuck_in_the_disk_does_not_hold_the_next() {
    let r = rig();
    r.show(1, "lent.mp4");
    let gate = r.hold("piece lent.mp4");
    let stuck = r.ask_piece(1, Some("bytes=0-"));
    r.gate_taken("piece lent.mp4");
    let next = r.ask_piece(1, Some("bytes=5-9"));
    assert_eq!(next.recv_timeout(SOON).expect("answered"), part(5, 5));
    drop(gate);
    assert_eq!(stuck.recv_timeout(SOON).expect("answered"), part(0, CHUNK));
    r.idle();
}

#[test]
fn pieces_stuck_are_capped_and_the_next_is_refused() {
    let r = rig();
    r.show(1, "lent.mp4");
    let mut gates = Vec::new();
    let mut stuck = Vec::new();
    for _ in 0..MEDIA_PER_CONTENT {
        gates.push(r.hold("piece lent.mp4"));
        stuck.push(r.ask_piece(1, Some("bytes=0-0")));
        // (each takes its own gate before the next is set)
        r.gate_taken("piece lent.mp4");
    }
    assert_eq!(r.threads(), MEDIA_PER_CONTENT);
    assert_eq!(
        r.piece_now(1),
        None,
        "its file does not answer: a 404, at once"
    );
    drop(gates);
    for rx in stuck {
        assert_eq!(rx.recv_timeout(SOON).expect("answered"), part(0, 1));
    }
    r.idle();
}

/// Review of PR 16, M1: videos on a share that died keep their threads for ever, and the preview
/// still reads what the cursor goes to.
#[test]
fn videos_that_never_answer_leave_threads_to_the_preview() {
    let r = rig();
    let mut gates = Vec::new();
    let mut stuck = Vec::new();
    let mut token = 0;
    while stuck.len() < MEDIA_READS_MAX {
        token += 1;
        let name = if token % 2 == 1 { "lent.mp4" } else { "x.mp4" };
        r.show(token, name);
        for _ in 0..MEDIA_PER_CONTENT {
            gates.push(r.hold(&format!("piece {name}")));
            stuck.push(r.ask_piece(token, Some("bytes=0-0")));
            r.gate_taken(&format!("piece {name}"));
        }
    }
    assert_eq!(r.threads(), MEDIA_READS_MAX);
    r.show(token + 1, "lent.mp4");
    assert_eq!(
        r.piece_now(token + 1),
        None,
        "no thread for pieces is left: a 404, at once"
    );
    r.show(token + 2, "texte");
    drop(gates);
    drop(stuck);
    r.idle();
}
