use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::remote::{Connection, ConnectionId, RemoteKind, RemoteLocation};
use sha2::{Digest, Sha256};

use super::*;
use crate::lister::DirSource;
use crate::remote::{Access, MemoryRemote, RemoteDirs};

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

const C1: ConnectionId = ConnectionId::Saved(1);

fn at(path: &str) -> PathBuf {
    RemoteLocation {
        kind: RemoteKind::Sftp,
        connection: C1,
        path: path.into(),
    }
    .to_path()
    .unwrap()
}

fn root() -> RemoteLocation {
    RemoteLocation {
        kind: RemoteKind::Sftp,
        connection: C1,
        path: "/".into(),
    }
}

/// A server with `/srv`, its session, and a journal folder of its own.
fn setup(name: &str) -> (Arc<MemoryRemote>, Arc<dyn Session>, PathBuf) {
    let server = Arc::new(MemoryRemote::new(&[]));
    server.put_dir("/srv");
    server.set_checks(true);
    let dirs = RemoteDirs::new(Arc::new(NoDirs), server.clone());
    let vps = Connection::new(C1, "vps-prod", RemoteKind::Sftp);
    dirs.open(&Access::direct(&vps, None, None), 1, &mut |_| {})
        .unwrap();
    let session = dirs.session(C1).unwrap();
    let dir = std::env::temp_dir().join(format!("hold-journal-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    (server, session, dir)
}

fn step(stage: Stage, hash: Option<[u8; 32]>) -> Step {
    Step {
        connection: C1,
        folder: "/srv".into(),
        name: "a.txt".into(),
        temp: "/srv/.a.txt.hold-abcd1234-1".into(),
        aside: Some("/srv/.a.txt.hold-abcd1234-ancien".into()),
        hash,
        stage,
        old_etag: None,
    }
}

fn noted(dir: &Path, step: Step) {
    let mut journal = Journal::new(Some(dir), "abcd1234");
    journal.note(step).unwrap();
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[test]
fn a_step_is_on_the_disk_before_it_is_done_and_leaves_with_its_file() {
    let (_, _, dir) = setup("note");
    let mut journal = Journal::new(Some(&dir), "abcd1234");
    journal.note(step(Stage::Sending, None)).unwrap();
    let file = dir.join("remote-abcd1234.json");
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains(".a.txt.hold-abcd1234-1") && text.contains("\"envoi\""),
        "{text}"
    );
    journal
        .note(step(Stage::Publishing, Some(sha(b"x"))))
        .unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("\"publication\"") && !text.contains("\"envoi\""),
        "one step per file"
    );
    journal.done(C1, "/srv", "a.txt");
    assert!(!file.exists());
}

#[test]
fn a_cut_while_sending_published_nothing_and_offers_the_temporary_copy() {
    let (server, session, dir) = setup("sending");
    server.put("/srv/a.txt", b"old");
    server.put("/srv/.a.txt.hold-abcd1234-1", b"half");
    noted(&dir, step(Stage::Sending, None));
    let found = reconcile(&dir, &root(), session.as_ref());
    assert_eq!(
        found,
        vec![Reconciled::NotPublished {
            path: at("/srv/a.txt"),
            temp: Some(at("/srv/.a.txt.hold-abcd1234-1")),
        }]
    );
    assert_eq!(server.file("/srv/a.txt").unwrap(), b"old");
    assert!(
        server.file("/srv/.a.txt.hold-abcd1234-1").is_some(),
        "deleted only by the button"
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "settled");
}

#[test]
fn an_old_file_put_aside_before_the_cut_is_put_back() {
    let (server, session, dir) = setup("aside");
    server.put("/srv/.a.txt.hold-abcd1234-ancien", b"old");
    server.put("/srv/.a.txt.hold-abcd1234-1", b"new");
    noted(&dir, step(Stage::Aside, Some(sha(b"new"))));
    let found = reconcile(&dir, &root(), session.as_ref());
    assert!(
        matches!(found[..], [Reconciled::NotPublished { .. }]),
        "{found:?}"
    );
    assert_eq!(server.file("/srv/a.txt").unwrap(), b"old");
    assert!(server.file("/srv/.a.txt.hold-abcd1234-ancien").is_none());
}

#[test]
fn a_publication_is_recognised_only_by_its_hash() {
    let (server, session, dir) = setup("published");
    server.put("/srv/a.txt", b"new");
    server.put("/srv/.a.txt.hold-abcd1234-ancien", b"old");
    noted(&dir, step(Stage::Publishing, Some(sha(b"new"))));
    let found = reconcile(&dir, &root(), session.as_ref());
    assert_eq!(
        found,
        vec![Reconciled::Published {
            path: at("/srv/a.txt"),
            old: Some(at("/srv/.a.txt.hold-abcd1234-ancien")),
        }]
    );
    assert_eq!(
        server.file("/srv/.a.txt.hold-abcd1234-ancien").unwrap(),
        b"old"
    );
}

#[test]
fn neither_the_old_nor_the_new_is_unknown_and_nothing_is_deleted() {
    let (server, session, dir) = setup("unknown");
    server.put("/srv/a.txt", b"another client's");
    server.put("/srv/.a.txt.hold-abcd1234-ancien", b"old");
    server.put("/srv/.a.txt.hold-abcd1234-1", b"new");
    noted(&dir, step(Stage::Publishing, Some(sha(b"new"))));
    let found = reconcile(&dir, &root(), session.as_ref());
    assert_eq!(
        found,
        vec![Reconciled::Unknown {
            path: at("/srv/a.txt"),
            kept: vec![
                at("/srv/.a.txt.hold-abcd1234-ancien"),
                at("/srv/.a.txt.hold-abcd1234-1"),
            ],
        }]
    );
    assert_eq!(
        server.paths().len(),
        4,
        "/srv and its three files, all kept"
    );
}

#[test]
fn without_check_file_a_publication_cannot_be_recognised() {
    let (server, session, dir) = setup("nocheck");
    server.set_checks(false);
    server.put("/srv/a.txt", b"new");
    noted(&dir, step(Stage::Publishing, None));
    let found = reconcile(&dir, &root(), session.as_ref());
    assert!(
        matches!(found[..], [Reconciled::Unknown { .. }]),
        "{found:?}"
    );
}

#[test]
fn another_connection_s_steps_and_an_unreadable_journal_stay() {
    let (_, session, dir) = setup("others");
    let mut other = step(Stage::Sending, None);
    other.connection = ConnectionId::Saved(2);
    noted(&dir, other);
    fs::write(dir.join("remote-broken.json"), b"{not json").unwrap();
    let found = reconcile(&dir, &root(), session.as_ref());
    assert!(found.is_empty());
    assert!(dir.join("remote-abcd1234.json").exists());
    assert!(dir.join("remote-broken.json").exists(), "never guessed at");
}

/// A publication in place of `a.txt` (`new`) over the object `old`, noted, then cut.
fn in_place_cut(name: &str, old: Option<&[u8]>) -> (Arc<MemoryRemote>, Arc<dyn Session>, PathBuf) {
    let (server, session, dir) = setup(name);
    server.set_in_place(true);
    if let Some(old) = old {
        server.put("/srv/a.txt", old);
    }
    noted(
        &dir,
        Step {
            temp: String::new(),
            aside: None,
            old_etag: old.map(MemoryRemote::etag_of),
            ..step(Stage::InPlace, Some(sha(b"new")))
        },
    );
    (server, session, dir)
}

#[test]
fn in_place_the_new_object_there_is_published_confirmed() {
    let (server, session, dir) = in_place_cut("in-place-done", Some(b"old"));
    server.put("/srv/a.txt", b"new");
    let found = reconcile(&dir, &root(), session.as_ref());
    assert_eq!(
        found,
        vec![Reconciled::Published {
            path: at("/srv/a.txt"),
            old: None,
        }]
    );
    assert!(fs::read_dir(&dir).unwrap().next().is_none(), "settled");
}

#[test]
fn in_place_the_old_object_still_there_was_not_replaced() {
    let (_, session, dir) = in_place_cut("in-place-not", Some(b"old"));
    let found = reconcile(&dir, &root(), session.as_ref());
    assert_eq!(
        found,
        vec![Reconciled::NotPublished {
            path: at("/srv/a.txt"),
            temp: None,
        }]
    );
    // (a new file never written: nothing there)
    let (_, session, dir) = in_place_cut("in-place-new", None);
    assert_eq!(
        reconcile(&dir, &root(), session.as_ref()),
        vec![Reconciled::NotPublished {
            path: at("/srv/a.txt"),
            temp: None,
        }]
    );
}

#[test]
fn in_place_neither_the_old_nor_the_new_object_is_unknown_and_nothing_is_touched() {
    let (server, session, dir) = in_place_cut("in-place-unknown", Some(b"old"));
    server.put("/srv/a.txt", b"someone else's");
    let found = reconcile(&dir, &root(), session.as_ref());
    assert_eq!(
        found,
        vec![Reconciled::Unknown {
            path: at("/srv/a.txt"),
            kept: Vec::new(),
        }]
    );
    assert_eq!(server.file("/srv/a.txt").unwrap(), b"someone else's");
}
