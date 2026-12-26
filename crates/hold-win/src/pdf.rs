//! The pages of a PDF as pictures, by Windows' own reader (`Windows.Data.Pdf`).

use std::path::Path;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};
use std::time::Duration;

use hold_core::messages::{PDF_TOO_MANY_PAGES, PDF_TOO_SLOW};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::Streams::{DataReader, IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{E_FAIL, E_OUTOFMEMORY, ERROR_WRONG_PASSWORD};
use windows::Win32::System::Com::{CoIncrementMTAUsage, IStream, STGM_READ, STGM_SHARE_DENY_NONE};
use windows::Win32::System::WinRT::{BSOS_DEFAULT, CreateRandomAccessStreamOverStream};
use windows::Win32::UI::Shell::{SHCreateMemStream, SHCreateStreamOnFileEx};
use windows::core::{Error, PCWSTR};

use crate::wide::long_path;

/// Why a PDF, or one of its pages, does not show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfError {
    /// It needs a password to open.
    Protected,
    /// Past Hold's own limits (its pages, the time it takes to open): opened again it would
    /// cost as much. The whole sentence a person reads.
    GivenUp(&'static str),
    /// Another failure, in words a person reads: Windows' own message when it has one.
    Failed(String),
}

impl From<Error> for PdfError {
    fn from(e: Error) -> Self {
        if e.code() == ERROR_WRONG_PASSWORD.to_hresult() {
            return PdfError::Protected;
        }
        let message = e.message();
        PdfError::Failed(if message.trim().is_empty() {
            // the reader's own codes have no message
            format!("PDF illisible (erreur 0x{:08X})", e.code().0)
        } else {
            message.trim().to_string()
        })
    }
}

/// The widths a page is drawn at, and the greatest height, in pixels.
const MIN_WIDTH: u32 = 64;
const MAX_WIDTH: u32 = 4096;
const MAX_HEIGHT: u32 = 16384;

/// The most pages a document may have: a file of a few KB can claim millions of them.
const MAX_PAGES: u32 = 10_000;

/// How long a PDF may take to open.
pub const OPENING: Duration = Duration::from_secs(10);

/// How many openings given up are still going on in Windows (see [`Document::load`]).
static GIVEN_UP: AtomicUsize = AtomicUsize::new(0);

/// How many PDFs Hold gave up on that Windows is still opening, each with the memory and the
/// processor it takes. An opening counts from before its [`PdfError::GivenUp`] comes back
/// until its thread ends.
pub fn given_up_alive() -> usize {
    GIVEN_UP.load(Ordering::SeqCst)
}

/// Where an opening stands: counted in [`GIVEN_UP`] while it is given up on and not over.
#[derive(Default)]
struct Stage(AtomicU8);

impl Stage {
    const LEFT: u8 = 1;
    const OVER: u8 = 2;

    /// The caller waits no longer.
    fn leave(&self) {
        // (counted first: the thread may end, and count it out, at any moment)
        GIVEN_UP.fetch_add(1, Ordering::SeqCst);
        if self.0.swap(Self::LEFT, Ordering::SeqCst) == Self::OVER {
            GIVEN_UP.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// The thread is over.
    fn end(&self) {
        if self.0.swap(Self::OVER, Ordering::SeqCst) == Self::LEFT {
            GIVEN_UP.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Ends its stage when the thread ends, by a panic too.
struct Ending(Arc<Stage>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// An A4 sheet, in 1/96 inch.
const A4: (f32, f32) = (793.7, 1122.5);

/// An open PDF.
///
/// It is `Send` and `Sync`: any thread may use it, and several at once (behind an `Arc`).
/// The pages are drawn one at a time, so a second thread waits for the first one's page.
/// Every call blocks until Windows is done: make them on a worker thread, never on the
/// window's.
pub struct Document {
    pdf: Mutex<PdfDocument>,
    pages: u32,
}

impl Document {
    /// Opens the PDF at `path` (its full path). The file is read as its pages are asked
    /// for, and stays open as long as the document, shared for reading, writing and
    /// deleting.
    ///
    /// Refused: more than 10 000 pages, or more than 10 seconds to open.
    pub fn open(path: &Path) -> Result<Document, PdfError> {
        Self::open_within(path, OPENING)
    }

    /// [`open`](Self::open), given up after `wait`.
    pub fn open_within(path: &Path, wait: Duration) -> Result<Document, PdfError> {
        let name = long_path(path);
        Self::load(
            move || {
                let mode = STGM_READ | STGM_SHARE_DENY_NONE;
                // SAFETY: `name` is NUL-terminated UTF-16 that outlives the call; an existing file
                // is opened (no creation, no attributes) and no template is given.
                // https://learn.microsoft.com/windows/win32/api/shlwapi/nf-shlwapi-shcreatestreamonfileex
                unsafe { SHCreateStreamOnFileEx(PCWSTR(name.as_ptr()), mode.0, 0, false, None) }
            },
            wait,
        )
    }

    /// Opens a PDF held in memory (under 4 GB), within the limits of [`open`](Self::open).
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Document, PdfError> {
        Self::from_bytes_within(bytes, OPENING)
    }

    /// [`from_bytes`](Self::from_bytes), given up after `wait`.
    pub fn from_bytes_within(bytes: Vec<u8>, wait: Duration) -> Result<Document, PdfError> {
        if u32::try_from(bytes.len()).is_err() {
            return Err(PdfError::Failed("ce PDF est trop gros".into()));
        }
        Self::load(
            move || {
                // SAFETY: the call copies `bytes`, whose length (checked to fit) goes with it.
                // https://learn.microsoft.com/windows/win32/api/shlwapi/nf-shlwapi-shcreatememstream
                unsafe { SHCreateMemStream(Some(&bytes)) }.ok_or_else(|| Error::from(E_OUTOFMEMORY))
            },
            wait,
        )
    }

    /// Opens the PDF that `stream` makes, and waits for it at most `wait`.
    ///
    /// On a thread of its own, which never initialises COM and so works in the multithreaded
    /// apartment: Windows reads the stream from its own threads, and one made on a caller in
    /// a single-threaded apartment would be called back there, where the caller is waiting
    /// for the answer.
    ///
    /// That thread can outlive the call: past `wait` the opening is cancelled, but Windows 11
    /// only marks it so and goes on to the end, with the memory and the processor it takes.
    /// The thread, and the file it holds open (shared), go when Windows is done;
    /// [`given_up_alive`] counts it until then.
    fn load(
        stream: impl FnOnce() -> windows::core::Result<IStream> + Send + 'static,
        wait: Duration,
    ) -> Result<Document, PdfError> {
        enter_mta();
        let (tell_started, started) = mpsc::channel();
        let (tell_opened, opened) = mpsc::channel();
        let open = move || -> windows::core::Result<(PdfDocument, u32)> {
            // SAFETY: a live stream, to which the wrapper takes its own reference.
            // https://learn.microsoft.com/windows/win32/api/shcore/nf-shcore-createrandomaccessstreamoverstream
            let stream: IRandomAccessStream =
                unsafe { CreateRandomAccessStreamOverStream(&stream()?, BSOS_DEFAULT) }?;
            let opening = PdfDocument::LoadFromStreamAsync(&stream)?;
            let _ = tell_started.send(opening.clone());
            let pdf = opening.join()?;
            let pages = pdf.PageCount()?;
            Ok((pdf, pages))
        };
        let stage = Arc::new(Stage::default());
        let ending = Ending(stage.clone());
        std::thread::Builder::new()
            .name("hold-pdf-open".into())
            .spawn(move || {
                let _ending = ending;
                // (nobody listens any more once the caller has given up)
                let _ = tell_opened.send(open());
            })
            .map_err(|e| PdfError::Failed(e.to_string()))?;
        let (pdf, pages) = match opened.recv_timeout(wait) {
            Ok(opened) => opened?,
            Err(RecvTimeoutError::Timeout) => {
                if let Ok(opening) = started.try_recv() {
                    let _ = opening.Cancel();
                }
                stage.leave();
                return Err(PdfError::GivenUp(PDF_TOO_SLOW));
            }
            // the thread ended without an answer
            Err(RecvTimeoutError::Disconnected) => return Err(Error::from(E_FAIL).into()),
        };
        if pages > MAX_PAGES {
            return Err(PdfError::GivenUp(PDF_TOO_MANY_PAGES));
        }
        Ok(Document {
            pdf: Mutex::new(pdf),
            pages,
        })
    }

    fn lock(&self) -> MutexGuard<'_, PdfDocument> {
        // (nothing is left half done by a panic: the document only answers)
        self.pdf.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The width and height of each page as it is shown (turned by its own rotation), in
    /// 1/96 inch. A page Windows cannot read has the size of an A4 sheet, and its
    /// [`render`](Self::render) says why.
    pub fn pages(&self) -> Vec<(f32, f32)> {
        let pdf = self.lock();
        (0..self.pages)
            .map(|n| {
                pdf.GetPage(n)
                    .and_then(|page| page.Size())
                    .map(|size| (size.Width, size.Height))
                    .unwrap_or(A4)
            })
            .collect()
    }

    /// Page `page` (from 0) as a PNG `width` pixels wide, kept within 64 to 4096. A page
    /// that would be higher than 16384 pixels comes narrower, at that height.
    pub fn render(&self, page: u32, width: u32) -> Result<Vec<u8>, PdfError> {
        if page >= self.pages {
            return Err(PdfError::Failed(format!(
                "la page {} n'existe pas",
                u64::from(page) + 1
            )));
        }
        let pdf = self.lock();
        let page = pdf.GetPage(page)?;
        let size = page.Size()?;
        let (width, height) = fit((size.Width, size.Height), width)
            .ok_or_else(|| PdfError::Failed("la page n'a pas de taille".into()))?;
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth(width)?;
        options.SetDestinationHeight(height)?;
        // (a PNG on white unless the options say otherwise)
        let picture = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&picture, &options)?
            .join()?;
        let length = u32::try_from(picture.Size()?).map_err(|_| Error::from(E_OUTOFMEMORY))?;
        let reader = DataReader::CreateDataReader(&picture.GetInputStreamAt(0)?)?;
        let loaded = reader.LoadAsync(length)?.join()?;
        let mut png = vec![0; loaded as usize];
        reader.ReadBytes(&mut png)?;
        Ok(png)
    }
}

/// The pixels of a page of `size` drawn `width` wide, within the limits of
/// [`Document::render`]; `None` when the size makes no sense.
fn fit(size: (f32, f32), width: u32) -> Option<(u32, u32)> {
    let sides = [size.0, size.1];
    if !sides.iter().all(|side| side.is_finite() && *side > 0.0) {
        return None;
    }
    let ratio = f64::from(size.1) / f64::from(size.0);
    let width = width.clamp(MIN_WIDTH, MAX_WIDTH);
    let height = f64::from(width) * ratio;
    if height <= f64::from(MAX_HEIGHT) {
        return Some((width, (height.round() as u32).max(1)));
    }
    let width = f64::from(MAX_HEIGHT) / ratio;
    Some(((width.round() as u32).max(1), MAX_HEIGHT))
}

/// Keeps the process's multithreaded apartment alive from the first PDF on: the reader's
/// objects live in it, and a worker thread that never initialised COM works in it.
fn enter_mta() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: no argument; the usage is kept until the process ends, so nothing has to
        // balance it. Without it (it only fails out of memory) the calls that follow fail.
        // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-coincrementmtausage
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::with_com;
    use std::path::PathBuf;
    use std::time::Instant;

    const THREE: &[u8] = include_bytes!("../tests/data/trois-pages.pdf");
    const PROTECTED: &[u8] = include_bytes!("../tests/data/protege.pdf");

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hold-pdf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn picture(png: &[u8]) -> image::RgbaImage {
        image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .unwrap()
            .to_rgba8()
    }

    /// The pages of [`THREE`] are red in their top left quarter only.
    fn assert_page(png: &[u8], (width, height): (u32, u32)) {
        let page = picture(png);
        assert_eq!(page.dimensions(), (width, height));
        assert_eq!(page.get_pixel(width / 4, height / 4).0, [255, 0, 0, 255]);
        for (x, y) in [(3, 1), (1, 3), (3, 3)] {
            let white = page.get_pixel(width * x / 4, height * y / 4).0;
            assert_eq!(white, [255; 4], "at {x}/4, {y}/4");
        }
    }

    /// A PDF of one empty page of `width` by `height` points.
    fn one_page(width: u32, height: u32) -> Vec<u8> {
        pdf_of(&[
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_string(),
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] >>"),
        ])
    }

    /// A small PDF that says it has many pages: nodes that each name the next one as many
    /// times as `levels` says, down to a single page.
    fn many_pages(levels: &[usize]) -> Vec<u8> {
        let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string()];
        for (i, times) in levels.iter().enumerate() {
            let count: usize = levels[i..].iter().product();
            let kids = format!("{} 0 R ", i + 3).repeat(*times);
            objects.push(format!("<< /Type /Pages /Count {count} /Kids [{kids}] >>"));
        }
        objects.push("<< /Type /Page /MediaBox [0 0 72 72] >>".to_string());
        pdf_of(&objects)
    }

    /// A PDF of `objects`, numbered from 1, the first one its catalog.
    fn pdf_of(objects: &[String]) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        let size = objects.len() + 1;
        out.extend(format!("xref\n0 {size}\n0000000000 65535 f \n").bytes());
        for offset in offsets {
            out.extend(format!("{offset:010} 00000 n \n").bytes());
        }
        out.extend(
            format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes(),
        );
        out
    }

    #[test]
    fn pages_and_sizes() {
        let sizes = Document::from_bytes(THREE.to_vec()).unwrap().pages();
        let points = [(595.0, 842.0), (842.0, 595.0), (400.0, 300.0)];
        assert_eq!(sizes.len(), points.len());
        for (size, point) in sizes.iter().zip(points) {
            let expected = (point.0 * 96.0 / 72.0, point.1 * 96.0 / 72.0);
            assert!(
                (size.0 - expected.0).abs() < 1.0 && (size.1 - expected.1).abs() < 1.0,
                "{size:?} is not {expected:?}"
            );
        }
    }

    #[test]
    fn renders_a_png_of_the_width_asked() {
        let pdf = Document::from_bytes(THREE.to_vec()).unwrap();
        assert_page(&pdf.render(0, 595).unwrap(), (595, 842));
        assert_page(&pdf.render(1, 842).unwrap(), (842, 595));
        assert_page(&pdf.render(2, 800).unwrap(), (800, 600));
        assert_eq!(picture(&pdf.render(0, 0).unwrap()).width(), 64);
        assert_eq!(picture(&pdf.render(0, u32::MAX).unwrap()).width(), 4096);
    }

    #[test]
    fn a_very_long_page_is_drawn_narrower() {
        let pdf = Document::from_bytes(one_page(72, 7200)).unwrap();
        let page = picture(&pdf.render(0, 4096).unwrap());
        assert_eq!(page.dimensions(), (164, 16384));
    }

    #[test]
    fn a_page_s_pixels_follow_its_size() {
        assert_eq!(fit((100.0, 200.0), 500), Some((500, 1000)));
        assert_eq!(fit((100.0, 200.0), 1), Some((64, 128)));
        assert_eq!(fit((100.0, 200.0), 9000), Some((4096, 8192)));
        assert_eq!(fit((1.0, 1e9), 500), Some((1, 16384)));
        assert_eq!(fit((1e9, 1.0), 500), Some((500, 1)));
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(fit((bad, 10.0), 500), None);
            assert_eq!(fit((10.0, bad), 500), None);
        }
    }

    #[test]
    fn a_page_that_is_not_there_is_an_error() {
        let pdf = Document::from_bytes(THREE.to_vec()).unwrap();
        for page in [3, u32::MAX] {
            assert!(matches!(pdf.render(page, 500), Err(PdfError::Failed(m)) if !m.is_empty()));
        }
    }

    #[test]
    fn protected_is_told_apart() {
        let dir = temp("protected");
        let file = dir.join("protege.pdf");
        std::fs::write(&file, PROTECTED).unwrap();
        let opened = Document::open(&file).err();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(opened, Some(PdfError::Protected));
        assert_eq!(
            Document::from_bytes(PROTECTED.to_vec()).err(),
            Some(PdfError::Protected)
        );
    }

    #[test]
    fn garbage_is_an_error() {
        let failed = |bytes: &[u8]| match Document::from_bytes(bytes.to_vec()) {
            Err(PdfError::Failed(message)) => assert!(!message.is_empty()),
            other => panic!("{:?}", other.err()),
        };
        failed(b"");
        failed(b"ceci n'est pas un PDF");
        failed(b"%PDF-1.4\n");
        failed(&[0xFF; 4096]);
    }

    #[test]
    fn too_many_pages_are_refused() {
        let most = Document::from_bytes(many_pages(&[100, 100])).unwrap();
        assert_eq!(most.pages().len(), 10_000);
        assert_eq!(
            Document::from_bytes(many_pages(&[73, 137])).err(), // 10 001
            Some(PdfError::GivenUp(PDF_TOO_MANY_PAGES))
        );
    }

    /// (a stream slow to come stands for the PDFs Windows takes minutes to open; no other
    /// test gives up on an opening, so the count is this one's)
    #[test]
    fn an_opening_that_lasts_is_given_up_and_counted_until_it_ends() {
        let (release, held) = mpsc::channel::<()>();
        let slow = move || {
            let _ = held.recv();
            Err(Error::from(E_OUTOFMEMORY))
        };
        let got = Document::load(slow, Duration::from_millis(100)).err();
        assert_eq!(got, Some(PdfError::GivenUp(PDF_TOO_SLOW)));
        assert_eq!(given_up_alive(), 1);
        drop(release);
        let end = Instant::now() + Duration::from_secs(20);
        while given_up_alive() > 0 {
            assert!(Instant::now() < end, "still counted");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A PDF cut or damaged anywhere opens or not, and draws or not: it never panics.
    #[test]
    fn a_damaged_file_never_panics() {
        for n in (0..THREE.len()).step_by(60) {
            let mut flipped = THREE.to_vec();
            flipped[n] ^= 0x15;
            for bytes in [THREE[..n].to_vec(), flipped] {
                if let Ok(pdf) = Document::from_bytes(bytes) {
                    for page in 0..pdf.pages().len() {
                        let _ = pdf.render(page as u32, 64);
                    }
                }
            }
        }
    }

    #[test]
    fn a_file_that_is_not_there_gives_windows_own_message() {
        let got = Document::open(Path::new(r"C:\definitely\not\here\x.pdf")).err();
        let Some(PdfError::Failed(message)) = got else {
            panic!("{got:?}");
        };
        let known = [2, 3].map(crate::open::system_message);
        assert!(known.contains(&message), "{message:?}");
    }

    #[test]
    fn an_open_document_does_not_lock_its_file() {
        let dir = temp("lock");
        let file = dir.join("trois pages.pdf");
        std::fs::write(&file, THREE).unwrap();
        let pdf = Document::open(&file).unwrap();
        // another program may open it for writing, rename it and delete it
        drop(std::fs::OpenOptions::new().write(true).open(&file).unwrap());
        let moved = dir.join("ailleurs.pdf");
        std::fs::rename(&file, &moved).unwrap();
        std::fs::remove_file(&moved).unwrap();
        assert!(!moved.exists());
        assert_page(&pdf.render(0, 595).unwrap(), (595, 842));
        // once the document is closed nothing holds the folder
        drop(pdf);
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn a_long_path_opens() {
        let dir = temp("long");
        let mut deep = dir.clone();
        while deep.as_os_str().len() < 300 {
            deep.push("un-dossier-au-nom-assez-long");
        }
        std::fs::create_dir_all(&deep).unwrap();
        let file = deep.join("trois pages.pdf");
        std::fs::write(&file, THREE).unwrap();
        let count = Document::open(&file).map(|pdf| pdf.pages().len());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(count, Ok(3));
    }

    #[test]
    fn a_name_ending_in_a_dot_opens_that_file() {
        let dir = temp("dot");
        let long = crate::wide::verbatim(&dir);
        std::fs::write(long.join("a.pdf"), b"%PDF- autre").unwrap();
        std::fs::write(long.join("a.pdf."), THREE).unwrap();
        let count = Document::open(&dir.join("a.pdf.")).map(|pdf| pdf.pages().len());
        let _ = std::fs::remove_dir_all(&long);
        assert_eq!(count, Ok(3));
    }

    #[test]
    fn several_threads_share_a_document() {
        let dir = temp("threads");
        let file = dir.join("trois pages.pdf");
        std::fs::write(&file, THREE).unwrap();
        // opened on a thread that is gone when its pages are asked for
        let pdf = std::thread::spawn(move || Document::open(&file).unwrap())
            .join()
            .unwrap();
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    assert_eq!(pdf.pages().len(), 3);
                    assert_page(&pdf.render(0, 595).unwrap(), (595, 842));
                    assert_page(&pdf.render(1, 842).unwrap(), (842, 595));
                });
            }
        });
        drop(pdf);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The shell's workers are single-threaded apartments that pump no messages while they
    /// wait: a call that came back to them would never end.
    #[test]
    fn a_shell_worker_may_use_a_document() {
        let dir = temp("sta");
        let file = dir.join("trois pages.pdf");
        std::fs::write(&file, THREE).unwrap();
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let pdf = with_com(|| Document::open(&file).unwrap());
            let page = with_com(|| pdf.render(0, 595).unwrap());
            // (another thread draws it once the apartment it was opened in is gone)
            let again = std::thread::scope(|s| s.spawn(|| pdf.render(1, 842)).join().unwrap());
            with_com(|| drop(pdf));
            let count = with_com(|| Document::from_bytes(THREE.to_vec()).unwrap().pages().len());
            done.send((page, again.unwrap(), count)).unwrap();
        });
        let (page, again, count) = wait.recv_timeout(Duration::from_secs(30)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_page(&page, (595, 842));
        assert_page(&again, (842, 595));
        assert_eq!(count, 3);
    }
}
