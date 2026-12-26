//! What a preview shows, read from the disk: text and images by Hold, PDFs by Windows'
//! reader, the other images by the shell.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use hold_archive::ArchiveError;
use hold_core::archive::{ArchiveFault, opens_on_enter};
use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::ListError;
use hold_core::messages;
use hold_core::ops::Member;
use hold_core::preview::{
    IMAGE_MAX_BYTES, Kind, MEMBER_MEDIA_MAX, MEMBER_QUICK_MAX, Media, SHOW_MEDIA, TEXT_MAX,
    decode_as, image_size, is_media_ext, kind_of, media_facts, truncated_line,
};
use hold_core::state::{Content, PreviewJob};
use hold_win::pdf::{self, Document, PdfError};
use hold_win::read::{is_online_only, read_head};
use hold_win::wide::verbatim;
use hold_win::{drives, listing, open, props, thumbs, zone};

use super::extract::{
    Follow, KEEP_FREE, Room, Stop, is_single, needs_password, temp_copy, zone_of_archive,
};
use crate::archives::Tables;
use crate::preview::{FileId, Loaded, MediaFile, PdfGate, PreviewSource, Refused};
use crate::temp::TempDir;

/// How much of a file is read to tell what it is.
const HEAD: u64 = 64 << 10;
/// How far into a JPEG its size is looked for: a camera's metadata may fill the first 64 KiB.
const JPEG_HEAD: u64 = 1 << 20;
/// The box the shell's thumbnail of an image fits in, in pixels.
const SHELL_SIDE: u32 = 2048;
/// How many entries of a folder are counted before asking whether it is still wanted.
const BATCH: usize = 256;
/// How long a PDF may take to open. (Longer in the tests: other than Hold, they run by dozens at
/// once, and Windows' reader then takes over ten seconds on a small machine.)
const PDF_OPENING: Duration = match cfg!(test) {
    true => Duration::from_secs(120),
    false => pdf::OPENING,
};

/// Files and folders of the disk.
pub struct WinPreview {
    pdfs: PdfGate,
    /// The archives' tables and passwords.
    tables: Arc<Tables>,
    /// Where a file of an archive goes when Windows wants one, or when it is too big.
    temp: Arc<TempDir>,
    /// A video or a sound shows its player ([`SHOW_MEDIA`]; the tests set it).
    show_media: bool,
    /// The most of a video or a sound of an archive that is unpacked ([`MEMBER_MEDIA_MAX`]; the
    /// tests make it smaller).
    media_max: u64,
}

impl PreviewSource for WinPreview {
    fn load(&self, job: &PreviewJob, cancelled: &(dyn Fn() -> bool + Sync)) -> Loaded {
        let read = match &job.member {
            None => self.read(job, cancelled),
            Some((archive, member)) => self.member(job, archive, member, cancelled),
        };
        read.unwrap_or_else(|why| Loaded::failed(messages::read_failed(job.entry.is_dir(), &why)))
    }

    fn page(&self, doc: &Loaded, page: u32, width: u32) -> Option<Vec<u8>> {
        let pdf = doc.pdf.as_ref()?.downcast_ref::<Document>()?;
        pdf.render(page, width).ok()
    }

    fn chunk(&self, file: &MediaFile, start: u64, len: u64) -> Option<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = std::fs::File::open(verbatim(&file.path)).ok()?;
        f.seek(SeekFrom::Start(start)).ok()?;
        let mut bytes = Vec::with_capacity(len as usize);
        f.take(len).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }
}

impl WinPreview {
    /// Reading the archives through `tables`, with temporary copies in `temp`.
    pub fn new(tables: Arc<Tables>, temp: Arc<TempDir>) -> Self {
        Self {
            pdfs: PdfGate::default(),
            tables,
            temp,
            show_media: SHOW_MEDIA,
            media_max: MEMBER_MEDIA_MAX,
        }
    }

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
                    text: Some(decode_as(&head.bytes, job.encoding).text.into()),
                    ..Loaded::new(Content::Text {
                        note: truncated_line(head.bytes.len() as u64, head.size),
                    })
                }
            }
            Kind::Image(mime) => image(mime, head.bytes, size),
            Kind::ShellImage => {
                // (as much as 64 MB, of no use to the shell)
                drop(head);
                shell_image(&job.path, size)
            }
            Kind::Pdf => {
                let file = FileId {
                    path: job.path.clone(),
                    size: head.size,
                    modified_ms: entry.modified_ms,
                };
                let path = job.path.clone();
                return self.pdf(
                    file,
                    || Document::open_within(&path, PDF_OPENING),
                    cancelled,
                );
            }
            Kind::Media(media) if self.show_media => {
                let len = head.size;
                drop(head);
                return Ok(self.media(&job.path, media, len));
            }
            Kind::Other if opens_on_enter(&entry.name) => {
                return self.archive(&job.path, cancelled);
            }
            Kind::Media(_) | Kind::Other => Loaded::info(None),
        };
        if let Some((width, height)) = size {
            loaded.facts.push(messages::dimensions_fact(width, height));
        }
        Ok(loaded)
    }

    /// What the archive `path` holds, from the tables kept or read here. Its password is not asked.
    fn archive(&self, path: &Path, cancelled: &dyn Fn() -> bool) -> Result<Loaded, String> {
        let line = match self.tables.table(path, cancelled) {
            Ok(table) => {
                let (folders, files) = table.counts();
                messages::archive_summary(table.kind, folders, files, table.is_encrypted())
            }
            Err(ListError::Cancelled) => return Ok(Loaded::info(None)),
            // (the one known is no longer the right one: the same for who looks)
            Err(ListError::Archive(ArchiveFault::PasswordWrong)) => {
                messages::archive_fault(ArchiveFault::PasswordNeeded).to_string()
            }
            Err(ListError::Archive(fault)) => messages::archive_fault(fault).to_string(),
            Err(e) => return Err(list_message(e)),
        };
        Ok(Loaded::info(Some(&line)))
    }

    /// The file `member` of `archive`, by the rules of a file of the disk: decoded in memory up to
    /// [`MEMBER_QUICK_MAX`], through a temporary copy past it or when Windows wants a file; only
    /// its details past the job's limit. A folder: its count.
    fn member(
        &self,
        job: &PreviewJob,
        archive: &Path,
        member: &Member,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Loaded, String> {
        match self.unpacked(job, archive, member, cancelled) {
            Ok(loaded) => Ok(loaded),
            Err(Stop::Cancelled | Stop::TooBig) => Ok(Loaded::info(None)),
            Err(Stop::Locked(wrong)) => Ok(Loaded::locked(wrong)),
            Err(Stop::Because(why)) => Err(why),
        }
    }

    fn unpacked(
        &self,
        job: &PreviewJob,
        archive: &Path,
        member: &Member,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Loaded, Stop> {
        let table = self.tables.table(archive, &|| cancelled())?;
        if member.is_dir {
            let inside = table.children(&member.path);
            let inside = inside.ok_or_else(|| Stop::Because(open::system_message(2)))?;
            let folders = inside.iter().filter(|e| e.is_dir).count() as u64;
            return Ok(Loaded {
                facts: vec![messages::folder_fact(
                    folders,
                    inside.len() as u64 - folders,
                )],
                ..Loaded::info(None)
            });
        }
        let password = self.tables.passwords().get(archive);
        if password.is_none() && needs_password(&table, std::slice::from_ref(member), "") {
            return Err(Stop::Locked(false));
        }
        let size = table.weight(&member.path);
        // (a video or a sound: up to its own limit in either view, and played from a copy)
        let media = self.show_media && is_media_ext(&job.entry.ext.to_lowercase());
        if media && size > self.media_max {
            return Ok(Loaded::info(Some(&messages::member_media_too_big(size))));
        }
        if !media && size > job.limit {
            return Err(Stop::TooBig);
        }
        let limit = if media { self.media_max } else { job.limit };
        if !media && size <= MEMBER_QUICK_MAX {
            let max = job.limit.min(MEMBER_QUICK_MAX);
            let (path, key) = (&member.path, password.as_ref());
            match hold_archive::read_member(archive, path, max, key, &|| cancelled()) {
                Ok(bytes) => return self.in_memory(job, archive, bytes, cancelled),
                // (one whose size nobody knew, and that may be bigger)
                Err(ArchiveError::TooBig) if is_single(&table) && job.limit > max => {}
                Err(e) => return Err(e.into()),
            }
        }
        // (a size that is only announced is held to the limit by the room it may take)
        let mut room = Room {
            keep_free: KEEP_FREE,
            ..Room::default()
        };
        if is_single(&table) {
            let free = drives::space_of(&std::env::temp_dir()).map_or(0, |(free, _)| free);
            room.keep_free = KEEP_FREE.max(free.saturating_sub(limit));
        }
        let (go, quiet) = (|| false, |_, _| {});
        let follow = Follow::new(archive, cancelled, &go, &quiet);
        let (name, key) = (neutral(&job.entry.ext), password.as_ref());
        let temp = (&*self.temp, Some(name.as_str()));
        let copy = temp_copy(temp, archive, &table, key, &member.path, room, follow);
        let (folder, file) = match copy {
            Err(Stop::Because(_)) if is_single(&table) => return Err(Stop::TooBig),
            copy => copy?,
        };
        let copied = PreviewJob {
            token: job.token,
            entry: Entry::new(&name, EntryKind::File, size, job.entry.modified_ms, 0),
            path: file.clone(),
            member: None,
            limit: u64::MAX,
            encoding: job.encoding,
        };
        let mut loaded = self.read(&copied, cancelled).map_err(Stop::Because)?;
        // (a PDF reads its pages as they are asked for, a video or a sound its pieces as they
        // are played; all the rest is read)
        if loaded.pdf.is_some() || loaded.media.is_some() {
            loaded.keep = Some(Box::new(folder));
        }
        Ok(loaded)
    }

    /// A member decoded whole, `bytes`.
    fn in_memory(
        &self,
        job: &PreviewJob,
        archive: &Path,
        mut bytes: Vec<u8>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Loaded, Stop> {
        let (name, len) = (&job.entry.name, bytes.len() as u64);
        let head = |max: u64| &bytes[..bytes.len().min(max as usize)];
        let mut kind = kind_of(name, len, head(HEAD));
        if kind == Kind::Image("image/jpeg") {
            kind = kind_of(name, len, &bytes);
        }
        let size = image_size(&bytes);
        let mut loaded = match kind {
            Kind::Text => {
                bytes.truncate(TEXT_MAX as usize);
                Loaded {
                    text: Some(decode_as(&bytes, job.encoding).text.into()),
                    ..Loaded::new(Content::Text {
                        note: truncated_line(bytes.len() as u64, len),
                    })
                }
            }
            Kind::Image(mime) => image(mime, bytes, size),
            Kind::ShellImage => {
                let folder = self.temp.folder()?;
                let file = folder.path().join(neutral(&job.entry.ext));
                std::fs::write(&file, &bytes)?;
                drop(bytes);
                if let Some(zone) = zone_of_archive(archive) {
                    zone::set_zone(&file, &zone)?;
                }
                shell_image(&file, size)
            }
            Kind::Pdf => {
                let file = FileId {
                    path: job.path.clone(),
                    size: len,
                    modified_ms: job.entry.modified_ms,
                };
                let open = || Document::from_bytes_within(bytes, PDF_OPENING);
                return self.pdf(file, open, cancelled).map_err(Stop::Because);
            }
            // (a video or a sound is played from a file: a copy, decision 171)
            Kind::Media(_) | Kind::Other => Loaded::info(None),
        };
        if let Some((width, height)) = size {
            loaded.facts.push(messages::dimensions_fact(width, height));
        }
        Ok(loaded)
    }

    /// The video or the sound `path`, of `len` bytes, played from its file by pieces; its details
    /// and a sound's cover told by Windows (decision 169).
    fn media(&self, path: &Path, media: Media, len: u64) -> Loaded {
        let Media { mime, video } = media;
        // (a sound's cover is its thumbnail; none: the view shows the big note)
        let cover = (!video).then(|| thumbnail(path)).flatten();
        Loaded {
            facts: media_facts(&props::media_facts(path), video),
            bytes: cover.map(|png| ("image/png", png.into())),
            media: Some(MediaFile {
                path: path.to_path_buf(),
                len,
                mime,
            }),
            ..Loaded::new(Content::Media {
                mime: mime.into(),
                video,
            })
        }
    }

    /// The PDF `open` opens, known as `file`.
    fn pdf(
        &self,
        file: FileId,
        open: impl FnOnce() -> Result<Document, PdfError>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Loaded, String> {
        let alive = || pdf::given_up_alive() > 0;
        let turn = match self.pdfs.enter(file, cancelled, &alive) {
            Ok(turn) => turn,
            Err(Refused::Cancelled) => return Ok(Loaded::info(None)),
            Err(Refused::Because(why)) => return Ok(Loaded::failed(why)),
        };
        let document = match open() {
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

/// What the temporary copy of a file of an archive is called, for Windows to draw it: never its own
/// name, which may say anything; its type `ext` only when it is one of an image, a video or a
/// sound.
fn neutral(ext: &str) -> String {
    let ext = ext.to_lowercase();
    if is_media_ext(&ext) {
        // (for Windows to tell its details)
        return format!("media.{ext}");
    }
    let drawn = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg"];
    let known = drawn.contains(&&*ext) || kind_of(&format!("a.{ext}"), 0, &[0]) == Kind::ShellImage;
    format!("image.{}", if known { &ext } else { "img" })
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

/// The shell's picture of the image `path`, of `size` pixels; its details when there is none.
fn shell_image(path: &Path, size: Option<(u32, u32)>) -> Loaded {
    match thumbnail(path) {
        Some(png) => image("image/png", png, size),
        None => Loaded::info(None),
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
    messages::error_text(e, &open::system_message)
}

#[cfg(test)]
mod tests {
    use super::*;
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
            member: None,
            limit: u64::MAX,
            encoding: None,
        }
    }

    /// With no temporary copy: these files are on the disk.
    fn source() -> WinPreview {
        let nowhere = std::env::temp_dir().join("hold-preview-nowhere");
        WinPreview::new(Tables::new(), TempDir::new(nowhere, 0, 0))
    }

    fn load(job: &PreviewJob) -> Loaded {
        source().load(job, &|| false)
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

    /// `load`, again while the shell gives no picture: it has a few seconds for one, which a busy
    /// machine can use up.
    fn drawn(load: impl Fn() -> Loaded) -> Loaded {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let got = load();
            if got.bytes.is_some() || Instant::now() > end {
                return got;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn big_image_goes_through_the_shell() {
        let dir = Temp::new("big");
        let asked = dir.file("grande.bmp", &bitmap(10_016, 5_008));
        let got = drawn(|| load(&asked));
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
        let source = source();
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

    // ---- files of an archive ----

    use hold_core::ops::Member;
    use hold_core::preview::MEMBER_VIEWER_MAX;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    /// An archive of files made here, and a source whose temporary copies are beside it.
    struct Packed {
        dir: Temp,
        archive: PathBuf,
        source: WinPreview,
    }

    impl Packed {
        fn new(name: &str, format: hold_archive::Format, files: &[(&str, Vec<u8>)]) -> Self {
            Self::with(name, format, files, None)
        }

        fn with(
            name: &str,
            format: hold_archive::Format,
            files: &[(&str, Vec<u8>)],
            password: Option<&str>,
        ) -> Self {
            let dir = Temp::new(name);
            let from = dir.0.join("d");
            std::fs::create_dir(&from).unwrap();
            for (name, bytes) in files {
                std::fs::write(from.join(name), bytes).unwrap();
            }
            let archive = dir.0.join(format!("a.{}", format.extension()));
            let options = hold_archive::CompressOptions {
                password: password.map(Into::into),
                ..Default::default()
            };
            let no = || false;
            hold_archive::compress_with(&[from], &archive, format, 1, &options, &mut |_| {}, &no)
                .unwrap();
            let temp = TempDir::new(dir.0.join("Hold"), 1, 2);
            let source = WinPreview::new(Tables::new(), temp);
            Self {
                dir,
                archive,
                source,
            }
        }

        fn job(&self, name: &str, is_dir: bool, size: u64, limit: u64) -> PreviewJob {
            let kind = if is_dir {
                EntryKind::Dir
            } else {
                EntryKind::File
            };
            let path = if name.is_empty() {
                "d".into()
            } else {
                format!("d/{name}")
            };
            let entry = Entry::new(name, kind, size, 0, 0);
            PreviewJob {
                token: ViewToken(1),
                path: self.archive.join("d").join(name),
                entry,
                member: Some((self.archive.clone(), Member { path, is_dir, size })),
                limit,
                encoding: None,
            }
        }

        fn load(&self, name: &str, size: u64, limit: u64) -> Loaded {
            let job = self.job(name, false, size, limit);
            self.source.load(&job, &|| false)
        }

        /// The temporary copies there now.
        fn copies(&self) -> usize {
            std::fs::read_dir(self.dir.0.join("Hold").join("1-2")).map_or(0, |d| d.count())
        }
    }

    const ZIP: hold_archive::Format = hold_archive::Format::Zip;

    #[test]
    fn a_member_is_shown_as_the_file_it_is() {
        let three = include_bytes!("../../../hold-win/tests/data/trois-pages.pdf");
        let locked = include_bytes!("../../../hold-win/tests/data/protege.pdf");
        let picture = bitmap(2_000, 1_000);
        let long = vec![b'a'; TEXT_MAX as usize * 2];
        let far = jpeg(20, 800, 600);
        let files = [
            ("a.txt", b"bonjour".to_vec()),
            ("b.bmp", picture.clone()),
            ("c.pdf", three.to_vec()),
            ("d.pdf", locked.to_vec()),
            ("e.log", long),
            ("f.jpg", far.clone()),
            ("g.bin", vec![0, 1, 2]),
        ];
        let p = Packed::new("member", ZIP, &files);
        let quick = |name: &str| p.load(name, 1, MEMBER_QUICK_MAX);
        let got = quick("a.txt");
        assert_eq!(got.content, Content::Text { note: None });
        assert_eq!(got.text.as_deref(), Some("bonjour"));
        let got = quick("b.bmp");
        let (mime, bytes) = got.bytes.unwrap();
        assert!(mime == "image/bmp" && bytes[..] == picture[..]);
        assert_eq!(got.facts, [messages::dimensions_fact(2_000, 1_000)]);
        let got = quick("c.pdf");
        assert_eq!(got.facts, [messages::pages_fact(3)], "{:?}", got.content);
        assert_eq!(png_size(&p.source.page(&got, 2, 800).unwrap()), (800, 600));
        assert_eq!(quick("d.pdf").content, info(Some(messages::PDF_PROTECTED)));
        let got = quick("e.log");
        assert!(matches!(&got.content, Content::Text { note: Some(_) }));
        assert_eq!(got.text.unwrap().len() as u64, TEXT_MAX);
        let got = quick("f.jpg");
        assert_eq!(got.facts, [messages::dimensions_fact(800, 600)]);
        assert!(got.bytes.unwrap().1[..] == far[..]);
        assert_eq!(quick("g.bin").content, info(None));
        // all of it in memory
        assert_eq!(p.copies(), 0);
        // the folder: its count, from the table
        let job = p.job("", true, 0, MEMBER_QUICK_MAX);
        let got = p.source.load(&job, &|| false);
        assert_eq!(got.facts, [messages::folder_fact(0, 7)]);
        // one that is not there
        let gone = p.load("z.txt", 1, MEMBER_QUICK_MAX);
        assert!(matches!(gone.content, Content::Failed { .. }));
    }

    /// Windows wants a file for some images: a copy, which goes as soon as the picture is made.
    #[test]
    fn an_image_for_the_shell_goes_through_a_copy() {
        let files = [("a.bmp", bitmap(10_016, 5_008)), ("b.tif", vec![0; 4])];
        let p = Packed::new("shell-member", ZIP, &files);
        let got = drawn(|| p.load("a.bmp", 1, MEMBER_QUICK_MAX));
        assert_eq!(png_size(&got.bytes.unwrap().1), (2048, 1024));
        assert_eq!(got.facts, [messages::dimensions_fact(10_016, 5_008)]);
        let got = p.load("b.tif", 1, MEMBER_QUICK_MAX);
        assert_eq!(got.content, info(None));
        assert_eq!(p.copies(), 0);
    }

    #[test]
    fn preview_limits_64_and_512_mib() {
        let over = MEMBER_QUICK_MAX as usize + 1;
        let text = vec![b'a'; over];
        let mut pdf = include_bytes!("../../../hold-win/tests/data/trois-pages.pdf").to_vec();
        // (what follows its end is not read)
        pdf.resize(over, b' ');
        let files = [("a.txt", text), ("b.pdf", pdf)];
        let p = Packed::new("limits", ZIP, &files);
        let size = over as u64;
        assert_eq!(p.load("a.txt", size, MEMBER_QUICK_MAX).content, info(None));
        // the viewer: through a copy, which goes with what was read
        let got = p.load("a.txt", size, MEMBER_VIEWER_MAX);
        assert!(matches!(&got.content, Content::Text { note: Some(_) }));
        assert_eq!(p.copies(), 0);
        // (whatever the list says its size is: the archive's word counts)
        assert_eq!(p.load("a.txt", 1, MEMBER_QUICK_MAX).content, info(None));
        assert_eq!(p.load("a.txt", 1, size - 1).content, info(None));
        // a PDF reads its file as its pages are asked for
        let got = p.load("b.pdf", size, MEMBER_VIEWER_MAX);
        assert_eq!(got.facts, [messages::pages_fact(3)], "{:?}", got.content);
        assert_eq!(p.copies(), 1);
        // (under no name of the archive's)
        let copy = p.dir.0.join("Hold").join("1-2");
        let copy = std::fs::read_dir(copy).unwrap().next().unwrap().unwrap();
        let file = std::fs::read_dir(copy.path()).unwrap().next().unwrap();
        assert_eq!(file.unwrap().file_name(), "image.img");
        assert!(p.source.page(&got, 1, 100).is_some());
        drop(got);
        assert_eq!(p.copies(), 0);
    }

    #[test]
    fn a_protected_member_says_so() {
        for format in [ZIP, hold_archive::Format::SevenZ] {
            let name = format!("secret-{}", format.extension());
            let files = [("a.txt", b"secret".to_vec())];
            let p = Packed::with(&name, format, &files, Some("sésame"));
            let got = p.load("a.txt", 6, MEMBER_VIEWER_MAX);
            assert_eq!(got.locked, Some(false), "{name}");
            assert_eq!(got.content, info(Some("Protégé par un mot de passe.")));
            use crate::archives::ArchiveFinder;
            let password = hold_core::archive::Password::new("sésame");
            let tables = &p.source.tables;
            tables.unlock(&p.archive, &password, &|| false).unwrap();
            let got = p.load("a.txt", 6, MEMBER_VIEWER_MAX);
            assert_eq!(got.text.as_deref(), Some("secret"));
        }
    }

    /// On an archive of the disk: what it holds, read without extracting and without a question.
    #[test]
    fn an_archive_says_what_it_holds() {
        use crate::archives::ArchiveFinder;
        use hold_core::archive::{ArchiveFault, Password};
        let files = [("a.txt", b"a".to_vec()), ("b.txt", b"b".to_vec())];
        let show = |p: &Packed, name: &str, stop: bool| {
            let entry = Entry::new(name, EntryKind::File, 0, 0, 0);
            p.source.load(&job(&p.dir.0, entry), &move || stop)
        };
        let p = Packed::new("summary", ZIP, &files);
        let summary = |kind| messages::archive_summary(kind, 1, 2, false);
        let got = show(&p, "a.zip", false);
        assert_eq!(got.content, info(Some(&summary("zip"))));
        assert_eq!(got.locked, None);
        // through the tables kept: the same one again
        let kept = |p: &Packed| p.source.tables.table(&p.archive, &|| false).unwrap();
        let first = kept(&p);
        show(&p, "a.zip", false);
        assert!(Arc::ptr_eq(&first, &kept(&p)));
        // no longer wanted: nothing is read
        let p = Packed::new("summary-late", hold_archive::Format::TarGz, &files);
        assert_eq!(show(&p, "a.tar.gz", true).content, info(None));
        assert_eq!(
            show(&p, "a.tar.gz", false).content,
            info(Some(&summary("tar.gz")))
        );
        // damaged; and a document that is an archive too is no archive here
        std::fs::write(p.dir.0.join("b.zip"), [0, 1, 2, 3]).unwrap();
        let damaged = messages::archive_fault(ArchiveFault::Damaged);
        assert_eq!(show(&p, "b.zip", false).content, info(Some(damaged)));
        std::fs::copy(&p.archive, p.dir.0.join("c.docx")).unwrap();
        assert_eq!(show(&p, "c.docx", false).content, info(None));
        // protected: said, never asked
        for format in [ZIP, hold_archive::Format::SevenZ] {
            let name = format!("summary-{}", format.extension());
            let p = Packed::with(&name, format, &files, Some("sésame"));
            let file = format!("a.{}", format.extension());
            let got = show(&p, &file, false);
            assert_eq!(got.locked, None);
            let line = match format {
                ZIP => messages::archive_summary("zip", 1, 2, true),
                _ => messages::archive_fault(ArchiveFault::PasswordNeeded).into(),
            };
            assert_eq!(got.content, info(Some(&line)));
            let password = Password::new("sésame");
            let tables = &p.source.tables;
            tables.unlock(&p.archive, &password, &|| false).unwrap();
            let line = messages::archive_summary(format.extension(), 1, 2, true);
            assert_eq!(show(&p, &file, false).content, info(Some(&line)));
        }
    }

    /// The service gives up a reading as soon as another entry is asked for.
    #[test]
    fn moving_on_cancels_and_removes_the_copy() {
        use crate::preview::{PreviewSink, Previews};
        /// The tokens whose content came.
        struct Came(std::sync::Mutex<Vec<u64>>);
        impl PreviewSink for Came {
            fn preview(&self, token: ViewToken, content: Content, _: Vec<[String; 2]>) {
                if content != Content::Reading {
                    self.0.lock().unwrap().push(token.0);
                }
            }
            fn locked(&self, _: ViewToken, _: bool) {}
        }
        /// Counts the readings that ended.
        struct Ended(WinPreview, Arc<AtomicBool>);
        impl PreviewSource for Ended {
            fn load(&self, job: &PreviewJob, cancelled: &(dyn Fn() -> bool + Sync)) -> Loaded {
                let got = self.0.load(job, cancelled);
                if job.token.0 == 1 {
                    assert!(cancelled(), "it was read to its end");
                    self.1.store(true, Ordering::SeqCst);
                }
                got
            }
            fn page(&self, _: &Loaded, _: u32, _: u32) -> Option<Vec<u8>> {
                None
            }
        }
        let big = 200 << 20;
        let files = [("a.txt", vec![b'a'; big]), ("b.txt", b"b".to_vec())];
        let p = Packed::new("moving", hold_archive::Format::TarGz, &files);
        let first = p.job("a.txt", false, big as u64, MEMBER_VIEWER_MAX);
        let mut second = p.job("b.txt", false, 1, MEMBER_VIEWER_MAX);
        second.token = ViewToken(2);
        // (the table first: what is given up is the copy)
        p.source.tables.table(&p.archive, &|| false).unwrap();
        let (came, ended) = (Arc::new(Came(Default::default())), Arc::default());
        let Packed { dir, source, .. } = p;
        let copies = || std::fs::read_dir(dir.0.join("Hold").join("1-2")).map_or(0, |d| d.count());
        let previews = Previews::new(Arc::new(Ended(source, Arc::clone(&ended))), came.clone());
        let wait = |what: &str, ok: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(60);
            while !ok() {
                assert!(Instant::now() < end, "{what}");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        previews.show(Some(first));
        wait("a copy is being made", &|| copies() == 1);
        previews.show(Some(second));
        wait("given up", &|| ended.load(Ordering::SeqCst));
        wait("the copy is gone", &|| copies() == 0);
        wait("the other came", &|| !came.0.lock().unwrap().is_empty());
        assert_eq!(*came.0.lock().unwrap(), [2]);
    }

    // ---- videos and sounds (decisions 167 to 171) ----

    /// A PCM WAV of `secs` seconds of silence, 16 bits, stereo, 44.1 kHz.
    fn wav(secs: u32) -> Vec<u8> {
        let (rate, block) = (44_100u32, 4u32);
        let data = secs * rate * block;
        let mut w = b"RIFF".to_vec();
        w.extend_from_slice(&(36 + data).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        w.extend_from_slice(&rate.to_le_bytes());
        w.extend_from_slice(&(rate * block).to_le_bytes());
        w.extend_from_slice(b"\x04\0\x10\0data");
        w.extend_from_slice(&data.to_le_bytes());
        w.resize(w.len() + data as usize, 0);
        w
    }

    /// The head of an MP4, and `len` bytes in all, `n % 251` at `n` past it.
    fn mp4(len: usize) -> Vec<u8> {
        let mut v = b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2".to_vec();
        let head = v.len();
        v.extend((head..len).map(|n| (n % 251) as u8));
        v
    }

    fn playing() -> WinPreview {
        let mut source = source();
        source.show_media = true;
        source
    }

    #[test]
    fn a_video_is_played_from_its_file_by_pieces() {
        let dir = Temp::new("video");
        let bytes = mp4(3 << 20);
        let job = dir.file("film.mp4", &bytes);
        let got = playing().load(&job, &|| false);
        let video = Content::Media {
            mime: "video/mp4".into(),
            video: true,
        };
        assert_eq!(got.content, video);
        let file = got.media.clone().expect("played from its file");
        assert_eq!(file.path, job.path);
        assert_eq!((file.len, file.mime), (bytes.len() as u64, "video/mp4"));
        assert!(got.text.is_none() && got.pdf.is_none());
        let s = playing();
        assert_eq!(s.chunk(&file, 0, 24).as_deref(), Some(&bytes[..24]));
        let at = (2 << 20) + 7;
        assert_eq!(
            s.chunk(&file, at, 1000).as_deref(),
            Some(&bytes[at as usize..][..1000])
        );
        let end = bytes.len() as u64 - 5;
        assert_eq!(
            s.chunk(&file, end, 1000).as_deref(),
            Some(&bytes[end as usize..]),
            "the end"
        );
        std::fs::remove_file(&job.path).unwrap();
        assert_eq!(s.chunk(&file, 0, 10), None, "a file that is gone: a 404");
    }

    #[test]
    fn a_sound_has_its_details_and_no_cover_when_it_has_none() {
        let dir = Temp::new("son");
        let got = playing().load(&dir.file("son.wav", &wav(3)), &|| false);
        let sound = Content::Media {
            mime: "audio/wav".into(),
            video: false,
        };
        assert_eq!(got.content, sound);
        assert_eq!(
            got.facts[0],
            ["Durée".to_string(), "0:03".to_string()],
            "{:?}",
            got.facts
        );
        assert!(got.facts.iter().any(|f| f[0] == "Son"), "{:?}", got.facts);
        assert!(got.bytes.is_none(), "a WAV has no cover: the big note");
    }

    #[test]
    fn without_its_player_a_video_shows_its_details_as_before() {
        let dir = Temp::new("sans-lecteur");
        let mut source = source();
        source.show_media = false;
        let got = source.load(&dir.file("son.wav", &wav(1)), &|| false);
        assert_eq!(got.content, info(None));
        assert!(got.media.is_none() && got.facts.is_empty());
    }

    #[test]
    fn a_video_online_only_is_not_read() {
        let dir = Temp::new("video-en-ligne");
        let job = dir.file("film.mp4", &mp4(1000));
        take_offline(&job.path);
        let mut job = job;
        job.entry.attrs = OFFLINE;
        let got = playing().load(&job, &|| false);
        assert_eq!(
            got.content,
            info(Some(messages::ONLINE_ONLY)),
            "decision 183"
        );
        assert!(got.media.is_none());
    }

    #[test]
    fn a_video_of_an_archive_is_played_from_its_copy_up_to_its_limit() {
        let small = mp4(70 << 20);
        let files = [("film.mp4", small.clone()), ("gros.mp4", mp4(5 << 20))];
        let mut p = Packed::new("video-archive", ZIP, &files);
        p.source.show_media = true;
        p.source.media_max = 80 << 20;
        // past the quick view's 64 MB: still played (decision 171), from a copy
        let got = p.load("film.mp4", small.len() as u64, MEMBER_QUICK_MAX);
        assert!(
            matches!(&got.content, Content::Media { video: true, .. }),
            "{:?}",
            got.content
        );
        let file = got.media.clone().expect("a copy");
        assert_eq!(file.len, small.len() as u64);
        assert_eq!(
            file.path.extension().unwrap(),
            "mp4",
            "its type kept, not its name"
        );
        assert_ne!(file.path.file_name().unwrap(), "film.mp4");
        assert_eq!(
            p.source.chunk(&file, 100, 50).as_deref(),
            Some(&small[100..150])
        );
        assert_eq!(p.copies(), 1);
        drop(got);
        assert_eq!(p.copies(), 0, "the copy goes with the preview");
        // past the limit: its details, and why
        p.source.media_max = 4 << 20;
        let got = p.load("gros.mp4", 5 << 20, MEMBER_VIEWER_MAX);
        let line = messages::member_media_too_big(5 << 20);
        assert_eq!(got.content, info(Some(&line)));
        assert!(got.media.is_none());
        assert_eq!(p.copies(), 0, "nothing unpacked");
    }
}
