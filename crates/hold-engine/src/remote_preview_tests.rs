use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::ListError;
use hold_core::remote::{Connection, ConnectionId, RemoteKind};
use hold_core::state::ViewToken;

use super::*;
use crate::lister::DirSource;
use crate::remote::{Access, MemoryRemote};

struct NoDirs;

impl DirSource for NoDirs {
    fn list(
        &self,
        _: &Path,
        _: usize,
        _: &dyn Fn() -> bool,
        _: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        Err(ListError::NotFound)
    }
}

/// The disk's previews: counted, to see that a server's files never reach them.
#[derive(Default)]
struct Disk(AtomicUsize);

impl PreviewSource for Disk {
    fn load(&self, _: &PreviewJob, _: &(dyn Fn() -> bool + Sync)) -> Loaded {
        self.0.fetch_add(1, Ordering::SeqCst);
        Loaded::info(Some("disque"))
    }

    fn page(&self, _: &Loaded, _: u32, _: u32) -> Option<Vec<u8>> {
        None
    }
}

fn setup() -> (RemotePreview, Arc<MemoryRemote>, Arc<Disk>) {
    let server = Arc::new(MemoryRemote::new(&[]));
    server.put_dir("/srv");
    let dirs = Arc::new(RemoteDirs::new(Arc::new(NoDirs), server.clone()));
    let vps = Connection::new(ConnectionId::Saved(1), "vps-prod", RemoteKind::Sftp);
    dirs.open(&Access::direct(&vps, None, None), 1, &mut |_| {})
        .unwrap();
    let disk = Arc::new(Disk::default());
    (RemotePreview::new(disk.clone(), dirs), server, disk)
}

fn at(path: &str) -> PathBuf {
    RemoteLocation {
        kind: RemoteKind::Sftp,
        connection: ConnectionId::Saved(1),
        path: path.into(),
    }
    .to_path()
    .unwrap()
}

fn job(path: PathBuf, name: &str, size: u64) -> PreviewJob {
    PreviewJob {
        token: ViewToken(1),
        path,
        entry: Entry::new(name, EntryKind::File, size, 0, 0),
        member: None,
        limit: REMOTE_IMAGE_MAX,
        encoding: None,
    }
}

const NOT_CANCELLED: &(dyn Fn() -> bool + Sync) = &|| false;

#[test]
fn a_text_on_a_server_shows_its_first_two_megabytes_and_says_so() {
    let (previews, server, disk) = setup();
    server.put("/srv/small.conf", b"server { listen 80; }");
    let small = previews.load(&job(at("/srv/small.conf"), "small.conf", 21), NOT_CANCELLED);
    assert_eq!(small.content, Content::Text { note: None });
    assert_eq!(small.text.as_deref(), Some("server { listen 80; }"));

    let big = vec![b'a'; (TEXT_MAX + 1000) as usize];
    server.put("/srv/big.log", &big);
    let loaded = previews.load(
        &job(at("/srv/big.log"), "big.log", big.len() as u64),
        NOT_CANCELLED,
    );
    let Content::Text { note: Some(note) } = &loaded.content else {
        panic!("a cut text says it: {:?}", loaded.content);
    };
    assert!(note.starts_with("Début du fichier : 2"), "{note}");
    assert_eq!(
        loaded.text.as_deref().map(str::len),
        Some(TEXT_MAX as usize)
    );
    assert_eq!(disk.0.load(Ordering::SeqCst), 0);
}

/// A PNG of `len` bytes, 2 × 3 pixels.
fn png(len: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03\x08\x02\0\0\0".to_vec();
    bytes.resize(len, 0);
    bytes
}

#[test]
fn an_image_on_a_server_is_read_whole_up_to_sixteen_megabytes_then_only_its_details() {
    let (previews, server, _) = setup();
    let image = png((TEXT_MAX * 3) as usize);
    server.put("/srv/photo.png", &image);
    let loaded = previews.load(
        &job(at("/srv/photo.png"), "photo.png", image.len() as u64),
        NOT_CANCELLED,
    );
    assert_eq!(
        loaded.content,
        Content::Image {
            width: Some(2),
            height: Some(3)
        }
    );
    assert_eq!(loaded.bytes.as_ref().map(|b| b.1.len()), Some(image.len()));

    let huge = png((REMOTE_IMAGE_MAX + 1) as usize);
    server.put("/srv/huge.png", &huge);
    let loaded = previews.load(
        &job(at("/srv/huge.png"), "huge.png", huge.len() as u64),
        NOT_CANCELLED,
    );
    assert_eq!(loaded.content, Content::Info { line: None });
    assert!(loaded.bytes.is_none());
}

#[test]
fn a_pdf_a_folder_or_a_program_on_a_server_shows_its_details_only() {
    let (previews, server, disk) = setup();
    server.put("/srv/doc.pdf", b"%PDF-1.7 ...");
    server.put(
        "/srv/setup.exe",
        b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xff\xff\0\0",
    );
    for (path, name) in [("/srv/doc.pdf", "doc.pdf"), ("/srv/setup.exe", "setup.exe")] {
        let loaded = previews.load(&job(at(path), name, 16), NOT_CANCELLED);
        assert_eq!(loaded.content, Content::Info { line: None }, "{name}");
    }
    let mut folder = job(at("/srv"), "srv", 0);
    folder.entry = Entry::new("srv", EntryKind::Dir, 0, 0, 0);
    assert_eq!(
        previews.load(&folder, NOT_CANCELLED).content,
        Content::Info { line: None }
    );
    // (and a file of the disk still goes to the disk's previews)
    previews.load(&job(PathBuf::from(r"C:\a.txt"), "a.txt", 1), NOT_CANCELLED);
    assert_eq!(disk.0.load(Ordering::SeqCst), 1);
}

#[test]
fn a_file_gone_or_a_lost_connection_says_why_it_was_not_read() {
    let (previews, server, _) = setup();
    let gone = previews.load(&job(at("/srv/gone.txt"), "gone.txt", 3), NOT_CANCELLED);
    assert!(
        matches!(gone.content, Content::Failed { .. }),
        "{:?}",
        gone.content
    );
    server.put("/srv/a.txt", b"abc");
    server.cut_at(1);
    let cut = previews.load(&job(at("/srv/a.txt"), "a.txt", 3), NOT_CANCELLED);
    let Content::Failed { message } = cut.content else {
        panic!("a cut reading fails");
    };
    assert!(message.contains("connexion perdue"), "{message}");
}

#[test]
fn a_video_or_a_pdf_on_a_server_receives_nothing_and_another_file_only_its_head() {
    let (previews, server, _) = setup();
    let big = vec![0u8; 50 * 1024 * 1024];
    for name in ["film.mp4", "rapport.pdf", "sauvegarde.zip"] {
        server.put(&format!("/srv/{name}"), &big);
        let loaded = previews.load(
            &job(at(&format!("/srv/{name}")), name, big.len() as u64),
            NOT_CANCELLED,
        );
        assert_eq!(loaded.content, Content::Info { line: None }, "{name}");
    }
    assert_eq!(
        server.bytes_read(),
        0,
        "told by their names: nothing received"
    );
    // (a name that tells nothing: its head only, to see what it is)
    server.put("/srv/data", &big);
    let loaded = previews.load(
        &job(at("/srv/data"), "data", big.len() as u64),
        NOT_CANCELLED,
    );
    assert_eq!(loaded.content, Content::Info { line: None });
    assert!(server.bytes_read() <= HEAD, "{}", server.bytes_read());
}

#[test]
fn a_file_that_shrank_since_it_was_listed_shows_whole() {
    let (previews, server, _) = setup();
    let image = png(1024 * 1024);
    server.put("/srv/photo.png", &image);
    // (listed at 3 MB, 1 MB now)
    let loaded = previews.load(
        &job(at("/srv/photo.png"), "photo.png", 3 * 1024 * 1024),
        NOT_CANCELLED,
    );
    assert_eq!(
        loaded.content,
        Content::Image {
            width: Some(2),
            height: Some(3)
        }
    );
    server.put("/srv/notes.txt", b"short now");
    let loaded = previews.load(
        &job(at("/srv/notes.txt"), "notes.txt", 3 * 1024 * 1024),
        NOT_CANCELLED,
    );
    assert_eq!(loaded.content, Content::Text { note: None });
}
