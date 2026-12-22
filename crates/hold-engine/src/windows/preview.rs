//! What a preview shows, read from the disk: text and images by Hold, PDFs by Windows'
//! reader, the other images by the shell.

use std::io;
use std::path::Path;

use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::messages;
use hold_core::preview::{
    IMAGE_MAX_BYTES, Kind, TEXT_MAX, decode, image_size, kind_of, truncated_line,
};
use hold_core::state::{Content, PreviewJob};
use hold_win::pdf::{self, Document, PdfError};
use hold_win::read::{is_online_only, read_head};
use hold_win::{listing, open, thumbs};

use crate::preview::{FileId, Loaded, PdfGate, PreviewSource, Refused};

/// How much of a file is read to tell what it is.
const HEAD: u64 = 64 << 10;
/// How far into a JPEG its size is looked for: a camera's metadata may fill the first 64 KiB.
const JPEG_HEAD: u64 = 1 << 20;
/// The box the shell's thumbnail of an image fits in, in pixels.
const SHELL_SIDE: u32 = 2048;
/// How many entries of a folder are counted before asking whether it is still wanted.
const BATCH: usize = 256;

/// Files and folders of the disk.
#[derive(Default)]
pub struct WinPreview {
    pdfs: PdfGate,
}

impl PreviewSource for WinPreview {
    fn load(&self, job: &PreviewJob, cancelled: &dyn Fn() -> bool) -> Loaded {
        let is_dir = job.entry.is_dir();
        match self.read(job, cancelled) {
            Ok(loaded) => loaded,
            Err(why) => Loaded::failed(messages::read_failed(is_dir, &why)),
        }
    }

    fn page(&self, doc: &Loaded, page: u32, width: u32) -> Option<Vec<u8>> {
        let pdf = doc.pdf.as_ref()?.downcast_ref::<Document>()?;
        pdf.render(page, width).ok()
    }
}

impl WinPreview {
    /// Windows' message, when it did not read it.
    fn read(&self, job: &PreviewJob, cancelled: &dyn Fn() -> bool) -> Result<Loaded, String> {
        // (before anything opens the file: that alone may download it)
        if is_online_only(job.entry.attrs) {
            return Ok(online_only(job.entry.is_dir()));
        }
        let entry = present(&job.path, &job.entry)?;
        if is_online_only(entry.attrs) {
            return Ok(online_only(entry.is_dir()));
        }
        if entry.is_dir() {
            return count(&job.path, cancelled);
        }
        let read = |max| read_head(&job.path, max, cancelled).map_err(io_message);
        let mut head = read(HEAD)?;
        let mut kind = kind_of(&entry.name, entry.size, &head);
        if kind == Kind::Image("image/jpeg") && image_size(&head).is_none() && entry.size > HEAD {
            head = read(JPEG_HEAD)?;
            kind = kind_of(&entry.name, entry.size, &head);
        }
        let size = image_size(&head);
        let mut loaded = match kind {
            _ if cancelled() => return Ok(Loaded::info(None)),
            Kind::Text => {
                let bytes = if entry.size > HEAD {
                    read(TEXT_MAX)?
                } else {
                    head
                };
                let note = truncated_line(bytes.len() as u64, entry.size);
                Loaded {
                    text: Some(decode(&bytes).text),
                    ..Loaded::new(Content::Text { note })
                }
            }
            Kind::Image(mime) => {
                let bytes = if entry.size > head.len() as u64 {
                    read(IMAGE_MAX_BYTES)?
                } else {
                    head
                };
                image(mime, bytes, size)
            }
            Kind::ShellImage => match thumbnail(&job.path) {
                Some(png) => image("image/png", png, size),
                None => Loaded::info(None),
            },
            Kind::Pdf => return self.pdf(&job.path, &entry, cancelled),
            Kind::Other => Loaded::info(None),
        };
        if let Some((width, height)) = size {
            loaded.facts.push(messages::dimensions_fact(width, height));
        }
        Ok(loaded)
    }

    fn pdf(
        &self,
        path: &Path,
        entry: &Entry,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Loaded, String> {
        let file = FileId {
            path: path.to_path_buf(),
            size: entry.size,
            modified_ms: entry.modified_ms,
        };
        let alive = || pdf::given_up_alive() > 0;
        let turn = match self.pdfs.enter(file, cancelled, &alive) {
            Ok(turn) => turn,
            Err(Refused::Cancelled) => return Ok(Loaded::info(None)),
            Err(Refused::Because(why)) => return Ok(Loaded::failed(why)),
        };
        let document = match Document::open(path) {
            Ok(document) => document,
            Err(PdfError::Protected) => return Ok(Loaded::info(Some(messages::PDF_PROTECTED))),
            Err(PdfError::GivenUp(why)) => {
                turn.give_up(why);
                return Ok(Loaded::failed(why));
            }
            Err(PdfError::Failed(why)) => return Err(why),
        };
        drop(turn);
        let pages: Vec<_> = document.pages().iter().map(|&(w, h)| [w, h]).collect();
        Ok(Loaded {
            facts: vec![messages::pages_fact(pages.len())],
            pdf: Some(Box::new(document)),
            ..Loaded::new(Content::Pdf { pages })
        })
    }
}

fn online_only(is_dir: bool) -> Loaded {
    // (listing a folder that is online only would fetch it)
    Loaded::info((!is_dir).then_some(messages::ONLINE_ONLY))
}

/// The entry as it is now: the list's may be old. Read from its folder, which does not open
/// the file; for a link, what it leads to is told by a handle that reads nothing.
fn present(path: &Path, listed: &Entry) -> Result<Entry, String> {
    let gone = || open::system_message(2);
    let dir = path.parent().ok_or_else(gone)?;
    let mut entry = listing::stat_entry(dir, &listed.name)
        .map_err(list_message)?
        .ok_or_else(gone)?;
    if entry.link {
        use std::os::windows::fs::MetadataExt;
        let target = std::fs::metadata(path).map_err(io_message)?;
        entry.attrs |= target.file_attributes();
        entry.size = target.len();
    }
    Ok(entry)
}

/// How many folders and files the folder holds, the hidden ones too.
fn count(dir: &Path, cancelled: &dyn Fn() -> bool) -> Result<Loaded, String> {
    let (mut folders, mut files) = (0, 0);
    let listed = listing::list_dir(dir, BATCH, cancelled, &mut |entries| {
        let dirs = entries.iter().filter(|e| e.is_dir()).count() as u64;
        folders += dirs;
        files += entries.len() as u64 - dirs;
    });
    match listed {
        Ok(_) => Ok(Loaded {
            facts: vec![messages::folder_fact(folders, files)],
            ..Loaded::info(None)
        }),
        Err(ListError::Cancelled) => Ok(Loaded::info(None)),
        Err(e) => Err(list_message(e)),
    }
}

fn image(mime: &'static str, bytes: Vec<u8>, size: Option<(u32, u32)>) -> Loaded {
    Loaded {
        bytes: Some((mime, bytes.into())),
        ..Loaded::new(Content::Image {
            width: size.map(|s| s.0),
            height: size.map(|s| s.1),
        })
    }
}

/// The shell's picture of the file, as PNG. Bounded in time ([`thumbs::get_image`]).
fn thumbnail(path: &Path) -> Option<Vec<u8>> {
    let bounds = (SHELL_SIDE, SHELL_SIDE);
    let picture = thumbs::get_image(path, bounds, thumbs::Kind::ThumbnailOnly).ok()?;
    thumbs::png(&picture)
}

fn io_message(e: io::Error) -> String {
    e.raw_os_error()
        .map(|code| open::system_message(code.cast_unsigned()))
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| e.to_string())
}

/// Windows' message for a folder's error, by the code it stands for.
fn list_message(e: ListError) -> String {
    let code = match e {
        ListError::AccessDenied => 5,
        ListError::NotFound => 2,
        ListError::NoMedia => 1112,
        ListError::NotReady => 21,
        ListError::NetworkPath | ListError::ServerSilent => 53,
        ListError::InvalidName => 123,
        ListError::NotADirectory => 267,
        ListError::Os(code) => code,
        ListError::Cancelled => 995,
    };
    open::system_message(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hold_core::entry::{EntryKind, attrs};
    use hold_core::state::ViewToken;
    use std::path::PathBuf;

    const OFFLINE: u32 = 0x1000;

    /// A folder of the test's own, removed when it ends.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("hold-preview-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> PreviewJob {
            std::fs::write(self.0.join(name), bytes).unwrap();
            job(&self.0, Entry::new(name, EntryKind::File, 0, 0, 0))
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn job(dir: &Path, entry: Entry) -> PreviewJob {
        PreviewJob {
            token: ViewToken(1),
            path: dir.join(&*entry.name),
            entry,
            in_viewer: false,
        }
    }

    fn load(job: &PreviewJob) -> Loaded {
        WinPreview::default().load(job, &|| false)
    }

    fn info(line: Option<&str>) -> Content {
        Content::Info {
            line: line.map(String::from),
        }
    }

    fn png_size(png: &[u8]) -> (u32, u32) {
        assert_eq!(&png[1..4], b"PNG");
        image_size(png).unwrap()
    }

    /// A black and white bitmap: many pixels in few bytes.
    fn bitmap(width: u32, height: u32) -> Vec<u8> {
        let row = width.div_ceil(32) * 4;
        let pixels = row * height;
        let mut b = b"BM".to_vec();
        for n in [62 + pixels, 0, 62, 40, width, height] {
            b.extend(n.to_le_bytes());
        }
        b.extend([1, 0, 1, 0]); // one plane, one bit a pixel
        for n in [0, pixels, 2835, 2835, 2, 0, 0, 0x00FF_FFFF] {
            b.extend(u32::to_le_bytes(n));
        }
        b.resize(b.len() + pixels as usize, 0x55);
        b
    }

    #[test]
    fn online_only_is_not_read() {
        let dir = Temp::new("online");
        let mut asked = dir.file("a.txt", b"bonjour");
        assert_eq!(load(&asked).content, Content::Text { note: None });
        // the list says it
        asked.entry.attrs = OFFLINE;
        let got = load(&asked);
        assert_eq!(got.content, info(Some(messages::ONLINE_ONLY)));
        assert!(got.text.is_none());
        // the list is old, the file says it
        asked.entry.attrs = 0;
        let done = std::process::Command::new("attrib")
            .arg("+O")
            .arg(&asked.path)
            .status()
            .unwrap();
        assert!(done.success());
        let got = load(&asked);
        assert_eq!(got.content, info(Some(messages::ONLINE_ONLY)));
        assert!(got.text.is_none());
        // a folder is not listed either
        let mut folder = job(&dir.0, Entry::new("d", EntryKind::Dir, 0, 0, OFFLINE));
        folder.entry.attrs |= attrs::DIRECTORY;
        let got = load(&folder);
        assert_eq!((got.content, got.facts), (info(None), vec![]));
    }

    #[test]
    fn big_image_goes_through_the_shell() {
        let dir = Temp::new("big");
        let asked = dir.file("grande.bmp", &bitmap(10_016, 5_008));
        let got = load(&asked);
        assert_eq!(
            got.content,
            Content::Image {
                width: Some(10_016),
                height: Some(5_008)
            }
        );
        assert_eq!(got.facts, [messages::dimensions_fact(10_016, 5_008)]);
        let (mime, bytes) = got.bytes.unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(png_size(&bytes), (2048, 1024));
    }

    #[test]
    fn an_image_is_handed_over_as_it_is() {
        let dir = Temp::new("image");
        let bytes = bitmap(2_000, 1_000); // past the head
        assert!(bytes.len() as u64 > HEAD);
        let got = load(&dir.file("a.bmp", &bytes));
        let (mime, served) = got.bytes.unwrap();
        assert_eq!(mime, "image/bmp");
        assert!(served[..] == bytes[..]);
        assert_eq!(got.facts, [messages::dimensions_fact(2_000, 1_000)]);
    }

    #[test]
    fn a_jpeg_whose_size_is_far_is_still_told_too_big() {
        let dir = Temp::new("jpeg");
        // 180 KiB of metadata, then the size
        let mut bytes = b"\xff\xd8".to_vec();
        for _ in 0..3 {
            bytes.extend(b"\xff\xe1\xf0\x00");
            bytes.resize(bytes.len() + 0xf000 - 2, 0);
        }
        bytes.extend(
            b"\xff\xc0\x00\x11\x08\x1f\x40\x1f\x40\x03\x01\x11\x00\x02\x11\x00\x03\x11\x00",
        );
        let got = load(&dir.file("a.jpg", &bytes));
        assert_eq!(got.facts, [messages::dimensions_fact(8_000, 8_000)]);
        // 64 megapixels: the shell's, which has no picture of this broken one
        assert_eq!(got.content, info(None));
        assert!(got.bytes.is_none());
    }

    #[test]
    fn an_image_without_a_thumbnail_shows_its_details() {
        let dir = Temp::new("nothumb");
        let got = load(&dir.file("a.tif", b"\0\0\0\0"));
        assert_eq!(got.content, info(None));
        assert!(got.bytes.is_none(), "not the type's icon");
    }

    #[test]
    fn folder_counts_its_items() {
        let dir = Temp::new("folder");
        let sub = dir.0.join("sous");
        std::fs::create_dir_all(sub.join("un").join("dedans")).unwrap();
        std::fs::create_dir(sub.join("deux")).unwrap();
        std::fs::write(sub.join("a.txt"), b"a").unwrap();
        let asked = job(&dir.0, Entry::new("sous", EntryKind::Dir, 0, 0, 0));
        let got = load(&asked);
        assert_eq!(got.content, info(None));
        assert_eq!(got.facts, [messages::folder_fact(2, 1)]);
    }

    #[test]
    fn a_long_text_stops_at_two_megabytes() {
        let dir = Temp::new("text");
        let whole = dir.file("a.txt", &vec![b'a'; HEAD as usize + 10]);
        let got = load(&whole);
        assert_eq!(got.content, Content::Text { note: None });
        assert_eq!(got.text.unwrap().len() as u64, HEAD + 10);
        let got = load(&dir.file("b.txt", &vec![b'a'; TEXT_MAX as usize * 2]));
        let note = Some(format!(
            "Début du fichier : 2{n}Mo sur 4{n}Mo",
            n = '\u{a0}'
        ));
        assert_eq!(got.content, Content::Text { note });
        assert_eq!(got.text.unwrap().len() as u64, TEXT_MAX);
    }

    #[test]
    fn a_file_that_is_gone_says_why() {
        let dir = Temp::new("gone");
        let asked = job(&dir.0, Entry::new("parti.txt", EntryKind::File, 1, 0, 0));
        let message = messages::read_failed(false, &open::system_message(2));
        assert_eq!(load(&asked).content, Content::Failed { message });
    }

    #[test]
    fn a_pdf_opens_draws_and_lets_its_file_go() {
        let dir = Temp::new("pdf");
        let three = include_bytes!("../../../hold-win/tests/data/trois-pages.pdf");
        let asked = dir.file("a.pdf", three);
        let source = WinPreview::default();
        let got = source.load(&asked, &|| false);
        let Content::Pdf { pages } = &got.content else {
            panic!("{:?}", got.content);
        };
        assert_eq!(pages.len(), 3);
        assert_eq!(got.facts, [messages::pages_fact(3)]);
        let page = source.page(&got, 2, 800).unwrap();
        assert_eq!(png_size(&page), (800, 600));
        assert_eq!(source.page(&got, 3, 800), None);
        std::fs::remove_file(&asked.path).unwrap();
        drop(got);
        std::fs::remove_dir(&dir.0).unwrap();
        // another one opens after it, and a protected one says so
        std::fs::create_dir(&dir.0).unwrap();
        let locked = include_bytes!("../../../hold-win/tests/data/protege.pdf");
        let got = source.load(&dir.file("b.pdf", locked), &|| false);
        assert_eq!(got.content, info(Some(messages::PDF_PROTECTED)));
    }
}
