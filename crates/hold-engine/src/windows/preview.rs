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
use hold_win::wide::verbatim;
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
        let entry = match present(&job.path, &job.entry) {
            Present::Here(entry) if is_online_only(entry.attrs) => {
                return Ok(online_only(entry.is_dir()));
            }
            Present::Here(entry) => entry,
            Present::Gone => return Err(open::system_message(2)),
            // (what it is now cannot be told: it is not read, and the list says why if it can)
            Present::Unknown(_) if is_online_only(job.entry.attrs) => {
                return Ok(online_only(job.entry.is_dir()));
            }
            Present::Unknown(why) => return Err(why),
        };
        if entry.is_dir() {
            return count(&job.path, cancelled);
        }
        let read = |max| read_head(&job.path, max, cancelled).map_err(io_message);
        let mut head = read(HEAD)?;
        let mut kind = kind_of(&entry.name, head.size, &head.bytes);
        if kind == Kind::Image("image/jpeg") && image_size(&head.bytes).is_none() && head.is_cut() {
            head = read(JPEG_HEAD)?;
            kind = kind_of(&entry.name, head.size, &head.bytes);
        }
        if let Kind::Image(_) = kind
            && head.is_cut()
        {
            head = read(IMAGE_MAX_BYTES)?;
            // (a JPEG may tell its size this far only, and the file may have grown)
            kind = kind_of(&entry.name, head.size, &head.bytes);
        }
        if cancelled() {
            return Ok(Loaded::info(None));
        }
        let size = image_size(&head.bytes);
        let mut loaded = match kind {
            Kind::Text => {
                if head.is_cut() {
                    head = read(TEXT_MAX)?;
                }
                Loaded {
                    text: Some(decode(&head.bytes).text.into()),
                    ..Loaded::new(Content::Text {
                        note: truncated_line(head.bytes.len() as u64, head.size),
                    })
                }
            }
            Kind::Image(mime) => image(mime, head.bytes, size),
            Kind::ShellImage => {
                // (as much as 64 MB, of no use to the shell)
                drop(head);
                match thumbnail(&job.path) {
                    Some(png) => image("image/png", png, size),
                    None => Loaded::info(None),
                }
            }
            Kind::Pdf => {
                let file = FileId {
                    path: job.path.clone(),
                    size: head.size,
                    modified_ms: entry.modified_ms,
                };
                return self.pdf(file, cancelled);
            }
            Kind::Other => Loaded::info(None),
        };
        if let Some((width, height)) = size {
            loaded.facts.push(messages::dimensions_fact(width, height));
        }
        Ok(loaded)
    }

    fn pdf(&self, file: FileId, cancelled: &dyn Fn() -> bool) -> Result<Loaded, String> {
        let path = file.path.clone();
        let alive = || pdf::given_up_alive() > 0;
        let turn = match self.pdfs.enter(file, cancelled, &alive) {
            Ok(turn) => turn,
            Err(Refused::Cancelled) => return Ok(Loaded::info(None)),
            Err(Refused::Because(why)) => return Ok(Loaded::failed(why)),
        };
        let document = match Document::open(&path) {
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

/// An entry now: the list's may be old.
enum Present {
    Here(Entry),
    Gone,
    /// It cannot be told, with Windows' message.
    Unknown(String),
}

/// `listed` as it is now. Read from its folder, which does not open the file; for a link, what
/// it leads to is told by a handle that reads nothing. The size may be behind what a program
/// is writing: the file itself says it ([`read_head`]).
fn present(path: &Path, listed: &Entry) -> Present {
    use std::os::windows::fs::MetadataExt;
    let Some(dir) = path.parent() else {
        return Present::Gone;
    };
    let mut entry = match listing::stat_entry(dir, &listed.name) {
        Ok(Some(entry)) => entry,
        Ok(None) => return Present::Gone,
        Err(e) => return Present::Unknown(list_message(e)),
    };
    if entry.link {
        match std::fs::metadata(verbatim(path)) {
            Ok(target) => entry.attrs |= target.file_attributes(),
            Err(e) => return Present::Unknown(io_message(e)),
        }
    }
    Present::Here(entry)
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

/// The shell's picture of the file, as PNG; none for a name the shell takes for another's (it
/// ends in a dot or a space). Bounded in time ([`thumbs::get_image`]).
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
        ListError::Archive(fault) => return messages::archive_fault(fault).to_string(),
    };
    open::system_message(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hold_core::entry::EntryKind;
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

    /// Sets the attribute of a file that is online only.
    fn take_offline(path: &Path) {
        let mut attrib = std::process::Command::new("attrib");
        let done = attrib.arg("+O").arg(path).status().unwrap();
        assert!(done.success());
    }

    #[test]
    fn online_only_is_not_read() {
        let dir = Temp::new("online");
        // the list is old, the file says it
        let asked = dir.file("a.txt", b"bonjour");
        take_offline(&asked.path);
        let got = load(&asked);
        assert_eq!(got.content, info(Some(messages::ONLINE_ONLY)));
        assert!(got.text.is_none());
        // a folder is not listed either
        let folder = job(&dir.0, Entry::new("d", EntryKind::Dir, 0, 0, 0));
        std::fs::create_dir(&folder.path).unwrap();
        take_offline(&folder.path);
        let got = load(&folder);
        assert_eq!((got.content, got.facts), (info(None), vec![]));
    }

    /// Windows drops a final dot or space from a plain path: another file's name.
    #[test]
    fn a_name_ending_in_a_dot_or_a_space_shows_that_file() {
        let dir = Temp::new("dot");
        let long = Temp(verbatim(&dir.0));
        let asked = |name: &str, bytes: &[u8]| {
            let file = long.0.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, bytes).unwrap();
            let (folder, name) = name.rsplit_once('\\').unwrap_or(("", name));
            let entry = Entry::new(name, EntryKind::File, 0, 0, 0);
            job(&dir.0.join(folder), entry)
        };
        let jobs = [("a.txt", "un"), ("a.txt.", "deux"), ("a.txt ", "trois")]
            .map(|(name, text)| (asked(name, text.as_bytes()), text));
        for (job, text) in &jobs {
            assert_eq!(load(job).text.as_deref(), Some(*text), "{:?}", job.path);
        }
        // the shell's picture is of that file, or there is none: never the other's
        for (name, twin) in [("grande.bmp.", "grande.bmp"), (r"d.\b.bmp", r"d\b.bmp")] {
            asked(twin, &bitmap(10_016, 5_008));
            let got = load(&asked(name, &bitmap(5_008, 10_016)));
            assert_eq!(got.facts, [messages::dimensions_fact(5_008, 10_016)]);
            if let Some((_, png)) = &got.bytes {
                assert_eq!(png_size(png), (1024, 2048), "{name}");
            }
        }
    }

    #[test]
    fn a_link_ending_in_a_dot_is_asked_itself() {
        let dir = Temp::new("link");
        let long = Temp(verbatim(&dir.0));
        for (target, name) in [("ici", "a"), ("nuage", "a.")] {
            std::fs::create_dir(dir.0.join(target)).unwrap();
            // (a junction: a symbolic link asks for a right; made under a plain name, then renamed)
            let made = std::process::Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .args([dir.0.join("lien"), dir.0.join(target)])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
            std::fs::rename(long.0.join("lien"), long.0.join(name)).unwrap();
        }
        take_offline(&dir.0.join("nuage"));
        let link = |name: &str| {
            let entry = listing::stat_entry(&dir.0, name).unwrap().unwrap();
            assert!(entry.link, "{name}");
            load(&job(&dir.0, entry)).facts
        };
        assert_eq!(link("a"), [messages::folder_fact(0, 0)]);
        // online only: not listed
        assert_eq!(link("a."), Vec::<[String; 2]>::new());
    }

    #[test]
    fn a_file_downloaded_since_the_list_is_read() {
        let dir = Temp::new("downloaded");
        let mut asked = dir.file("a.txt", b"bonjour");
        asked.entry.attrs = OFFLINE;
        assert_eq!(load(&asked).content, Content::Text { note: None });
    }

    #[test]
    fn a_file_whose_attributes_cannot_be_told_is_not_read() {
        let dir = Temp::new("doubt");
        // (no name: Windows is not even asked)
        let entry = |attrs| Entry::new("a?.txt", EntryKind::File, 1, 0, attrs);
        let got = load(&job(&dir.0, entry(OFFLINE)));
        assert_eq!(got.content, info(Some(messages::ONLINE_ONLY)));
        let got = load(&job(&dir.0, entry(0)));
        assert!(matches!(got.content, Content::Failed { .. }));
    }

    /// The folder does not know the size of a file while a program writes it.
    #[test]
    fn a_file_being_written_is_read_to_its_present_end() {
        use std::io::Write;
        let dir = Temp::new("written");
        let write = |name: &str, bytes: &[u8]| {
            let mut file = std::fs::File::create(dir.0.join(name)).unwrap();
            file.write_all(bytes).unwrap();
            (
                file,
                job(&dir.0, Entry::new(name, EntryKind::File, 0, 0, 0)),
            )
        };
        let (_log, asked) = write("a.log", &[b'a'; 200_000]);
        let got = load(&asked);
        assert_eq!(got.content, Content::Text { note: None });
        assert_eq!(got.text.unwrap().len(), 200_000);

        let (_log, asked) = write("b.log", &vec![b'a'; 5 << 20]);
        let got = load(&asked);
        let note = Some(format!(
            "Début du fichier : 2{n}Mo sur 5{n}Mo",
            n = '\u{a0}'
        ));
        assert_eq!(got.content, Content::Text { note });
        assert_eq!(got.text.unwrap().len() as u64, TEXT_MAX);

        let picture = bitmap(2_000, 1_000);
        let (_image, asked) = write("c.bmp", &picture);
        assert!(load(&asked).bytes.unwrap().1[..] == picture[..]);
    }

    #[test]
    fn a_file_that_shrank_has_no_note() {
        let dir = Temp::new("shrank");
        let asked = dir.file("a.log", &vec![b'a'; 3 << 20]);
        let writer = std::fs::OpenOptions::new()
            .write(true)
            .open(&asked.path)
            .unwrap();
        writer.set_len(10).unwrap();
        let got = load(&asked);
        assert_eq!(got.content, Content::Text { note: None });
        assert_eq!(got.text.unwrap().len(), 10);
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

    /// A JPEG of `segments` times 60 KiB of metadata, then its size.
    fn jpeg(segments: usize, width: u16, height: u16) -> Vec<u8> {
        let mut bytes = b"\xff\xd8".to_vec();
        for _ in 0..segments {
            bytes.extend(b"\xff\xe1\xf0\x00");
            bytes.resize(bytes.len() + 0xf000 - 2, 0);
        }
        bytes.extend(b"\xff\xc0\x00\x11\x08");
        bytes.extend(height.to_be_bytes());
        bytes.extend(width.to_be_bytes());
        bytes.extend(b"\x03\x01\x11\x00\x02\x11\x00\x03\x11\x00");
        bytes
    }

    #[test]
    fn a_jpeg_whose_size_is_far_is_still_told_too_big() {
        let dir = Temp::new("jpeg");
        for segments in [3, 20] {
            // 64 megapixels: the shell's, which has no picture of this broken one
            let bytes = jpeg(segments, 8_000, 8_000);
            assert_eq!(bytes.len() as u64 > JPEG_HEAD, segments == 20);
            let got = load(&dir.file("a.jpg", &bytes));
            assert_eq!(got.facts, [messages::dimensions_fact(8_000, 8_000)]);
            assert_eq!(got.content, info(None));
            assert!(got.bytes.is_none());
            // a smaller one is served
            let bytes = jpeg(segments, 800, 600);
            let got = load(&dir.file("b.jpg", &bytes));
            assert_eq!(got.facts, [messages::dimensions_fact(800, 600)]);
            assert!(got.bytes.unwrap().1[..] == bytes[..]);
        }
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
