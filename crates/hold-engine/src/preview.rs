//! The preview service (lot 4): reads the entry the quick view or the viewer is on, and
//! keeps what the `hold-view` protocol and the `preview_text` command serve of it.
//!
//! - A request waits until the cursor has rested for [`REST`]; only the last one is read.
//!   What was shown is kept, and served under its own token, until the new content comes, or
//!   until « Lecture… » ([`READING`] later).
//! - Each reading has a thread of its own: one stuck on a dead share does not hold the next.
//!   Threads, stuck ones included, are at most [`MAX_THREADS`].
//! - The pages of a PDF are drawn one at a time, the newest asked first, on a thread that
//!   lives while there are some; the last [`PAGES_KEPT`] are kept.
//! - Everything of a content is freed, off the caller's thread, as soon as another takes its
//!   place or no view needs it; a PDF on a thread of its own, for closing its file may never
//!   end on a dead share.
//!
//! What to do and when is decided by [`Shared::step`], run by the `hold-preview` thread; the
//! tests run it themselves, with a clock of their own.

mod media;
mod pdf_gate;

pub use media::{CHUNK, MediaAnswer, MediaFile, MediaRespond, Portion, byte_range, portion};
pub use pdf_gate::{FileId, PdfGate, Refused, Turn};

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hold_core::messages;
use hold_core::state::{Content, PreviewJob, ViewToken};

/// How long the cursor rests before its entry is read.
pub const REST: Duration = Duration::from_millis(80);

/// The same, for a file of a server (SFTP, FTP, S3): not to load the server at each row.
pub const REMOTE_REST: Duration = Duration::from_millis(300);

/// How long the cursor rests before the entry of `job` is read.
fn rest(job: &PreviewJob) -> Duration {
    match hold_core::remote::RemoteLocation::from_path(&job.path) {
        Some(_) => REMOTE_REST,
        None => REST,
    }
}

/// How long a reading lasts before « Lecture… » takes the place of the previous content.
pub const READING: Duration = Duration::from_millis(300);

/// How many drawn pages of a PDF are kept; past it, the one asked least recently goes.
pub const PAGES_KEPT: usize = 8;

/// How many pages may wait to be drawn; past it the oldest one (scrolled past) is dropped,
/// answered `None`.
pub const PAGES_WAITING: usize = 16;

/// How many threads may live at once, readings given up and still stuck in the disk
/// included; past it a request waits for one to end.
pub const MAX_THREADS: usize = 16;

/// How many pieces of one video or sound may be read at once: the player rarely asks more, and
/// a file that stopped answering holds no more threads than this (review of PR 16, M1).
pub const MEDIA_PER_CONTENT: usize = 2;

/// How many pieces of videos and sounds may be read at once in all: the other half of
/// [`MAX_THREADS`] is left to the preview, even when every piece is stuck in a dead share.
pub const MEDIA_READS_MAX: usize = MAX_THREADS / 2;

/// The service's thread wakes at least this often, to notice that the service has gone.
const NOTICE_STOP: Duration = Duration::from_secs(1);

/// Reads files and folders for a preview: the disk on Windows, a fake in tests.
pub trait PreviewSource: Send + Sync + 'static {
    /// Reads `job`'s entry. Blocks: called on a thread of its own. Once `cancelled` says yes
    /// the answer is thrown away, so it should come soon, whatever it is.
    fn load(&self, job: &PreviewJob, cancelled: &(dyn Fn() -> bool + Sync)) -> Loaded;
    /// Page `page` (from 0) of the PDF `doc` holds, as a PNG `width` pixels wide. Blocks:
    /// called on a worker thread.
    fn page(&self, doc: &Loaded, page: u32, width: u32) -> Option<Vec<u8>>;
    /// `len` bytes of the video or the sound `file`, from `start`: fewer at its end, `None` when
    /// it does not answer. Blocks, maybe for ever on a dead share: called on a thread of its own.
    fn chunk(&self, file: &MediaFile, start: u64, len: u64) -> Option<Vec<u8>> {
        let _ = (file, start, len);
        None
    }
}

/// What was read of an entry.
pub struct Loaded {
    /// What it is, for the state.
    pub content: Content,
    /// The facts only the reading gives (`Dimensions`, `Pages`, a folder's counts).
    pub facts: Vec<[String; 2]>,
    /// A text, decoded.
    pub text: Option<Arc<str>>,
    /// An image: its MIME type and its bytes.
    pub bytes: Option<(&'static str, Arc<[u8]>)>,
    /// An open PDF, of the source's own type ([`PreviewSource::page`] gets it back).
    pub pdf: Option<Box<dyn Any + Send + Sync>>,
    /// What lives as long as the content, freed after its PDF: the temporary copy that is read.
    pub keep: Option<Box<dyn Any + Send + Sync>>,
    /// It could not be read for want of its archive's password; `true`: the one known is wrong.
    pub locked: Option<bool>,
    /// A video or a sound: the file it is played from, by pieces ([`Previews::media`]).
    pub media: Option<MediaFile>,
}

impl Loaded {
    /// `content` alone.
    pub fn new(content: Content) -> Self {
        Self {
            content,
            facts: Vec::new(),
            text: None,
            bytes: None,
            pdf: None,
            keep: None,
            locked: None,
            media: None,
        }
    }

    /// A file of an archive that needs a password; `wrong`: the one known is not its own.
    pub fn locked(wrong: bool) -> Self {
        Self {
            locked: Some(wrong),
            ..Self::info(Some(messages::MEMBER_LOCKED))
        }
    }

    /// Only the details, with a sentence or not.
    pub fn info(line: Option<&str>) -> Self {
        Self::new(Content::Info {
            line: line.map(String::from),
        })
    }

    /// A failure, in a whole sentence.
    pub fn failed(message: impl Into<String>) -> Self {
        Self::new(Content::Failed {
            message: message.into(),
        })
    }
}

/// Where what a request became goes: the state, in the app.
pub trait PreviewSink: Send + Sync + 'static {
    /// What `token` shows now. Called under the service's lock, so that « Lecture… » never
    /// comes after the content: returns at once, and never calls the service.
    fn preview(&self, token: ViewToken, content: Content, facts: Vec<[String; 2]>);

    /// What `token` asked for needs its archive's password ([`Loaded::locked`]); called just before
    /// [`preview`](Self::preview), as it is.
    fn locked(&self, token: ViewToken, wrong: bool);
}

/// A picture the protocol serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Its MIME type.
    pub mime: &'static str,
    /// Its bytes.
    pub bytes: Arc<[u8]>,
}

/// What to do with a picture: `None` when there is none, or for a token that is not the
/// shown content's.
pub type Respond = Box<dyn FnOnce(Option<Picture>) + Send>;

/// Tells the time; the tests move it by hand.
type Clock = Box<dyn Fn() -> Instant + Send + Sync>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The last request, until its content comes.
struct Wanted {
    token: ViewToken,
    /// Its entry, and when to read it; `None` once its reading has started.
    job: Option<(Instant, PreviewJob)>,
    /// When to say « Lecture… »; `None` once said.
    say_at: Option<Instant>,
    /// Asked by its reading.
    cancelled: Arc<AtomicBool>,
}

/// A page's number and the width it is drawn at.
type PageKey = (u32, u32);

/// A page to draw.
struct PageAsk {
    page: u32,
    width: u32,
    respond: Respond,
}

/// The content shown.
struct Shown {
    token: ViewToken,
    loaded: Arc<Loaded>,
    /// The pages kept, by number and width; the one asked last at the back.
    pages: VecDeque<(PageKey, Arc<[u8]>)>,
    /// The pages waiting to be drawn, the newest at the back.
    waiting: VecDeque<PageAsk>,
    /// A thread draws its pages.
    drawing: bool,
}

impl Shown {
    fn new(token: ViewToken, loaded: Loaded) -> Self {
        Self {
            token,
            loaded: Arc::new(loaded),
            pages: VecDeque::new(),
            waiting: VecDeque::new(),
            drawing: false,
        }
    }

    /// The page kept, now the one asked last.
    fn kept(&mut self, page: u32, width: u32) -> Option<Picture> {
        let at = self.pages.iter().position(|(k, _)| *k == (page, width))?;
        let found = self.pages.remove(at)?;
        let bytes = found.1.clone();
        self.pages.push_back(found);
        Some(png(bytes))
    }

    fn keep(&mut self, page: u32, width: u32, bytes: Arc<[u8]>) {
        if self.pages.len() >= PAGES_KEPT {
            self.pages.pop_front();
        }
        self.pages.push_back(((page, width), bytes));
    }

    fn has_page(&self, page: u32) -> bool {
        self.loaded.pdf.is_some()
            && matches!(&self.loaded.content, Content::Pdf { pages } if (page as usize) < pages.len())
    }
}

fn png(bytes: Arc<[u8]>) -> Picture {
    Picture {
        mime: "image/png",
        bytes,
    }
}

#[derive(Default)]
struct State {
    /// The highest token asked: a request that comes with a smaller one is late.
    last: u64,
    wanted: Option<Wanted>,
    shown: Option<Shown>,
    /// Threads alive, those stuck included: at most [`MAX_THREADS`].
    threads: usize,
    /// Pieces of videos and sounds being read, by the token they were asked under: at most
    /// [`MEDIA_PER_CONTENT`] each and [`MEDIA_READS_MAX`] in all (counted in `threads` too).
    media_reads: HashMap<ViewToken, usize>,
    /// What is shown no more, to free on the service's thread.
    gone: Vec<Shown>,
    /// The PDFs shown no more, to free on a thread of their own.
    gone_pdfs: Vec<Shown>,
    /// A thread was started for them and has not taken them yet. Not set while it closes
    /// them: stuck there, it does not keep the next ones open.
    closing_pending: bool,
    /// Answers to give on the service's thread (an image is copied as it is handed over).
    answers: Vec<(Respond, Option<Picture>)>,
}

impl State {
    /// Whether one more piece of the video or the sound shown under `token` may be read.
    fn media_read_free(&self, token: ViewToken) -> bool {
        let all: usize = self.media_reads.values().sum();
        self.threads < MAX_THREADS
            && all < MEDIA_READS_MAX
            && self.media_reads.get(&token).copied().unwrap_or(0) < MEDIA_PER_CONTENT
    }

    /// A piece read under `token` is over, answered or not.
    fn media_read_over(&mut self, token: ViewToken) {
        if let Some(n) = self.media_reads.get_mut(&token) {
            *n -= 1;
            if *n == 0 {
                self.media_reads.remove(&token);
            }
        }
    }

    /// Gives up the last request, if its content has not come.
    fn forget_wanted(&mut self) {
        if let Some(w) = self.wanted.take() {
            w.cancelled.store(true, Ordering::SeqCst);
        }
    }

    fn retire_shown(&mut self) {
        let Some(mut shown) = self.shown.take() else {
            return;
        };
        // (the view does not wait for ever for the pages not drawn)
        let waiting = shown.waiting.drain(..);
        self.answers.extend(waiting.map(|ask| (ask.respond, None)));
        if shown.loaded.pdf.is_some() {
            self.gone_pdfs.push(shown);
        } else {
            self.gone.push(shown);
        }
    }

    /// The content shown, if it is `token`'s.
    fn shown_as(&mut self, token: ViewToken) -> Option<&mut Shown> {
        self.shown.as_mut().filter(|s| s.token == token)
    }

    /// When something is next to do; `None` when only a call or the end of a thread brings
    /// some.
    fn due(&self, now: Instant) -> Option<Instant> {
        let free = self.threads < MAX_THREADS;
        let draw = free
            && self
                .shown
                .as_ref()
                .is_some_and(|s| !s.drawing && !s.waiting.is_empty());
        let close = free && !self.closing_pending && !self.gone_pdfs.is_empty();
        if draw || close || !self.gone.is_empty() || !self.answers.is_empty() {
            return Some(now);
        }
        let w = self.wanted.as_ref()?;
        let read = w.job.as_ref().map(|(at, _)| *at).filter(|_| free);
        read.into_iter().chain(w.say_at).min()
    }
}

struct Shared {
    source: Arc<dyn PreviewSource>,
    sink: Arc<dyn PreviewSink>,
    clock: Clock,
    state: Mutex<State>,
    wake: Condvar,
    /// The service goes. Not in the state: its drop may come from inside the sink, under the
    /// state's lock.
    stop: AtomicBool,
}

impl Shared {
    fn new(source: Arc<dyn PreviewSource>, sink: Arc<dyn PreviewSink>, clock: Clock) -> Arc<Self> {
        Arc::new(Self {
            source,
            sink,
            clock,
            state: Mutex::default(),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        })
    }

    /// Does everything that is due now: starts the reading of a request that rested, says
    /// « Lecture… », starts drawing pages, gives the answers, frees what is shown no more.
    fn step(self: &Arc<Self>) {
        let (gone, answers) = {
            let mut s = lock(&self.state);
            let s = &mut *s;
            let now = (self.clock)();
            self.start_reading(s, now);
            if let Some(w) = &mut s.wanted
                && w.say_at.is_some_and(|at| at <= now)
            {
                w.say_at = None;
                let token = w.token;
                s.retire_shown();
                self.sink.preview(token, Content::Reading, Vec::new());
            }
            self.start_drawing(s);
            self.start_closing(s);
            (std::mem::take(&mut s.gone), std::mem::take(&mut s.answers))
        };
        for (respond, picture) in answers {
            respond(picture);
        }
        drop(gone);
    }

    fn start_reading(self: &Arc<Self>, s: &mut State, now: Instant) {
        if s.threads >= MAX_THREADS {
            return;
        }
        let Some(w) = &mut s.wanted else {
            return;
        };
        let Some((_, job)) = w.job.take_if(|(at, _)| *at <= now) else {
            return;
        };
        let (token, cancelled) = (w.token, w.cancelled.clone());
        let me = self.clone();
        s.threads += 1;
        let spawned = std::thread::Builder::new()
            .name("hold-preview-read".into())
            .spawn(move || {
                let asked = || cancelled.load(Ordering::SeqCst) || me.stopped();
                // (a panic would leave « Lecture… » for ever, and its thread counted)
                let loaded = catch_unwind(AssertUnwindSafe(|| me.source.load(&job, &asked)))
                    .unwrap_or_else(|_| {
                        Loaded::failed(messages::read_failed(
                            job.entry.is_dir(),
                            messages::INTERNAL_ERROR,
                        ))
                    });
                drop(me.finish(token, loaded));
                me.thread_over();
            });
        if let Err(e) = spawned {
            s.threads -= 1;
            let loaded = Loaded::failed(messages::read_failed(false, &e.to_string()));
            self.put(s, token, loaded);
        }
    }

    /// A reading is over: shows it if it is still wanted, else gives it back, to free once the
    /// lock is released.
    fn finish(&self, token: ViewToken, loaded: Loaded) -> Option<Loaded> {
        let mut s = lock(&self.state);
        if self.stopped() || s.wanted.as_ref().is_none_or(|w| w.token != token) {
            return Some(loaded);
        }
        self.put(&mut s, token, loaded);
        None
    }

    fn put(&self, s: &mut State, token: ViewToken, loaded: Loaded) {
        s.wanted = None;
        s.retire_shown();
        let (content, facts) = (loaded.content.clone(), loaded.facts.clone());
        if let Some(wrong) = loaded.locked {
            self.sink.locked(token, wrong);
        }
        s.shown = Some(Shown::new(token, loaded));
        self.sink.preview(token, content, facts);
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn thread_over(&self) {
        lock(&self.state).threads -= 1;
        self.wake.notify_all();
    }

    fn start_drawing(self: &Arc<Self>, s: &mut State) {
        if s.threads >= MAX_THREADS {
            return;
        }
        let Some(shown) = &mut s.shown else {
            return;
        };
        if shown.drawing || shown.waiting.is_empty() {
            return;
        }
        shown.drawing = true;
        s.threads += 1;
        let (me, token) = (self.clone(), shown.token);
        let spawned = std::thread::Builder::new()
            .name("hold-preview-page".into())
            .spawn(move || {
                while me.draw_one(token) {}
                me.thread_over();
            });
        if spawned.is_err() {
            shown.drawing = false;
            s.threads -= 1;
            for ask in shown.waiting.drain(..) {
                s.answers.push((ask.respond, None));
            }
        }
    }

    /// Frees the PDFs shown no more. Without a free thread they wait, their files open.
    fn start_closing(self: &Arc<Self>, s: &mut State) {
        if s.threads >= MAX_THREADS || s.closing_pending || s.gone_pdfs.is_empty() {
            return;
        }
        let me = self.clone();
        s.threads += 1;
        s.closing_pending = true;
        let spawned = std::thread::Builder::new()
            .name("hold-preview-close".into())
            .spawn(move || {
                let gone = {
                    let mut s = lock(&me.state);
                    s.closing_pending = false;
                    std::mem::take(&mut s.gone_pdfs)
                };
                drop(gone);
                me.thread_over();
            });
        if spawned.is_err() {
            s.threads -= 1;
            s.closing_pending = false;
            // (on the service's thread then, once the lock is released)
            s.gone.append(&mut s.gone_pdfs);
        }
    }

    /// Draws the newest page waiting for `token`; false when there is none left, or when the
    /// preview changed.
    fn draw_one(&self, token: ViewToken) -> bool {
        let (ask, loaded, kept) = {
            let mut s = lock(&self.state);
            let Some(shown) = s.shown_as(token) else {
                return false;
            };
            let Some(ask) = shown.waiting.pop_back() else {
                shown.drawing = false;
                return false;
            };
            // (asked twice, it may have been drawn since)
            let kept = shown.kept(ask.page, ask.width);
            (ask, shown.loaded.clone(), kept)
        };
        if kept.is_some() {
            (ask.respond)(kept);
            return true;
        }
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            self.source.page(&loaded, ask.page, ask.width)
        }))
        .ok()
        .flatten()
        .map(Arc::<[u8]>::from);
        drop(loaded);
        let picture = {
            let mut s = lock(&self.state);
            match (s.shown_as(token), drawn) {
                (Some(shown), Some(bytes)) => {
                    shown.keep(ask.page, ask.width, bytes.clone());
                    Some(png(bytes))
                }
                _ => None,
            }
        };
        (ask.respond)(picture);
        true
    }

    /// The service's thread: a step each time there is something to do, until it goes.
    fn run(self: &Arc<Self>) {
        loop {
            {
                let mut s = lock(&self.state);
                loop {
                    if self.stopped() {
                        return;
                    }
                    let now = (self.clock)();
                    let wait = s.due(now).map_or(NOTICE_STOP, |at| {
                        at.saturating_duration_since(now).min(NOTICE_STOP)
                    });
                    if wait.is_zero() {
                        break;
                    }
                    s = self
                        .wake
                        .wait_timeout(s, wait)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
            }
            self.step();
        }
    }
}

/// The preview service: one content at a time, the last one asked.
pub struct Previews {
    shared: Arc<Shared>,
}

impl Previews {
    /// A service reading from `source` and telling `sink`; starts its thread.
    pub fn new(source: Arc<dyn PreviewSource>, sink: Arc<dyn PreviewSink>) -> Self {
        let shared = Shared::new(source, sink, Box::new(Instant::now));
        let run = shared.clone();
        let _ = std::thread::Builder::new()
            .name("hold-preview".into())
            .spawn(move || run.run());
        Self { shared }
    }

    /// Reads `job` once the cursor has rested, in the place of the request before it; `None`
    /// stops, and frees what is shown. A job whose token is not above every other is late,
    /// and dropped.
    ///
    /// Never waits nor frees anything itself: it may be called under the state's lock, which
    /// keeps a stop (it has no token) in its place among the requests.
    pub fn show(&self, job: Option<PreviewJob>) {
        {
            let mut s = lock(&self.shared.state);
            match job {
                Some(job) if job.token.0 <= s.last => return,
                Some(job) => {
                    s.last = job.token.0;
                    s.forget_wanted();
                    let read_at = (self.shared.clock)() + rest(&job);
                    s.wanted = Some(Wanted {
                        token: job.token,
                        say_at: Some(read_at + READING),
                        job: Some((read_at, job)),
                        cancelled: Arc::default(),
                    });
                }
                None => {
                    s.forget_wanted();
                    s.retire_shown();
                }
            }
        }
        self.shared.wake.notify_all();
    }

    /// The text shown under `token`; `None` for another token, or another kind of content.
    pub fn text(&self, token: ViewToken) -> Option<String> {
        // (the text alone, not the content: its last owner frees it, and closes its PDF)
        let text = lock(&self.shared.state)
            .shown_as(token)?
            .loaded
            .text
            .clone()?;
        // (copied once the lock is released)
        Some(text.to_string())
    }

    /// Hands the image shown under `token` to `respond`, on the service's thread; `None` at
    /// once for another token, or another kind of content.
    pub fn image(&self, token: ViewToken, respond: Respond) {
        {
            let mut s = lock(&self.shared.state);
            let bytes = s.shown_as(token).and_then(|c| c.loaded.bytes.clone());
            if let Some((mime, bytes)) = bytes {
                s.answers.push((respond, Some(Picture { mime, bytes })));
                self.shared.wake.notify_all();
                return;
            }
        }
        respond(None);
    }

    /// Hands page `page` (from 0) of the PDF shown under `token`, `width` pixels wide, to
    /// `respond`, on a worker thread; `None` at once for another token or a page that is not
    /// there, and later for a page that is not drawn (too many were asked after it, the
    /// preview changed, Windows failed).
    pub fn page(&self, token: ViewToken, page: u32, width: u32, respond: Respond) {
        {
            let mut s = lock(&self.shared.state);
            let s = &mut *s;
            if let Some(shown) = s
                .shown
                .as_mut()
                .filter(|c| c.token == token && c.has_page(page))
            {
                if let Some(kept) = shown.kept(page, width) {
                    s.answers.push((respond, Some(kept)));
                } else {
                    shown.waiting.push_back(PageAsk {
                        page,
                        width,
                        respond,
                    });
                    if shown.waiting.len() > PAGES_WAITING
                        && let Some(old) = shown.waiting.pop_front()
                    {
                        s.answers.push((old.respond, None));
                    }
                }
                self.shared.wake.notify_all();
                return;
            }
        }
        respond(None);
    }
}

impl Previews {
    /// Hands the piece the `Range` header `range` asks of the video or the sound shown under
    /// `token` to `respond`, read on a thread of its own (decision 170); `None` at once for
    /// another token or another kind of content, or with no thread free.
    pub fn media(&self, token: ViewToken, range: Option<&str>, respond: MediaRespond) {
        let shared = &self.shared;
        let ask = {
            let mut s = lock(&shared.state);
            let loaded = s.shown_as(token).map(|c| c.loaded.clone());
            let file = loaded.as_ref().and_then(|l| l.media.clone());
            match (loaded, file) {
                (Some(loaded), Some(file)) => match byte_range(range, file.len) {
                    None => Err(Some(MediaAnswer::Unsatisfiable { total: file.len })),
                    // (past a cap the file is taken as not answering: the player says so)
                    Some(_) if !s.media_read_free(token) => Err(None),
                    Some((start, len)) => {
                        s.threads += 1;
                        *s.media_reads.entry(token).or_default() += 1;
                        Ok((loaded, file, start, len))
                    }
                },
                _ => Err(None),
            }
        };
        let (loaded, file, start, len) = match ask {
            Ok(ask) => ask,
            Err(answer) => return respond(answer),
        };
        let me = shared.clone();
        let respond = Arc::new(Mutex::new(Some(respond)));
        let answer = respond.clone();
        let spawned = std::thread::Builder::new()
            .name("hold-preview-media".into())
            .spawn(move || {
                // (the content, its temporary copy with it, lives while its piece is read)
                let read = catch_unwind(AssertUnwindSafe(|| me.source.chunk(&file, start, len)));
                drop(loaded);
                let piece =
                    read.ok()
                        .flatten()
                        .filter(|b| !b.is_empty())
                        .map(|bytes| MediaAnswer::Part {
                            mime: file.mime,
                            start,
                            total: file.len,
                            bytes,
                        });
                if let Some(respond) = lock(&answer).take() {
                    respond(piece);
                }
                lock(&me.state).media_read_over(token);
                me.thread_over();
            });
        if spawned.is_err() {
            let mut s = lock(&shared.state);
            s.media_read_over(token);
            s.threads -= 1;
            drop(s);
            if let Some(respond) = lock(&respond).take() {
                respond(None);
            }
        }
    }
}

impl Drop for Previews {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.wake.notify_all();
    }
}

#[cfg(test)]
mod tests;
