use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::ops::queue::Lanes;
use hold_core::ops::{Outcome, Resolve, SendBackEnd, SendBackQuestion, Work};
use hold_core::remote::{Connection, ConnectionId, RemoteKind, RemoteLocation};

use super::*;
use crate::edition::{Editions, Finished, Journal, SendState};
use crate::lister::DirSource;
use crate::ops::{OpCtl, OpSource};
use crate::remote::{Access, MemoryRemote, RemoteDirs};
use crate::remote_ops::RemoteOps;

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

struct NoDisk;

impl OpSource for NoDisk {
    fn lanes(&self, _: &[PathBuf]) -> Lanes {
        Lanes::default()
    }
    fn run(&self, _: &Work, _: &OpCtl) -> Outcome {
        Outcome::default()
    }
    fn bin_refused(&self, _: &[PathBuf]) -> Vec<PathBuf> {
        Vec::new()
    }
    fn name_taken(&self, _: &Path) -> Option<String> {
        None
    }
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

struct Setup {
    ops: RemoteOps,
    server: Arc<MemoryRemote>,
    root: PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const FILE: &str = "/etc/nginx/nginx.conf";

fn setup(name: &str) -> Setup {
    let server = Arc::new(MemoryRemote::new(&[]));
    server.put_dir("/etc");
    server.put_dir("/etc/nginx");
    server.put(FILE, b"worker 1;");
    let dirs = Arc::new(RemoteDirs::new(Arc::new(NoDirs), server.clone()));
    let vps = Connection::new(ConnectionId::Saved(1), "vps-prod", RemoteKind::Sftp);
    dirs.open(&Access::direct(&vps, None, None), 1, &mut |_| {})
        .unwrap();
    let root = std::env::temp_dir().join(format!("hold-remote-edit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut ops = RemoteOps::new(Arc::new(NoDisk), dirs).with_editions(Editions::new(root.clone()));
    ops.waits = Vec::new();
    ops.pause = Box::new(|_: Duration| {});
    Setup { ops, server, root }
}

fn ctl() -> OpCtl {
    OpCtl::answering(|_| Vec::new())
}

type Asked = Arc<Mutex<Vec<(SendBackQuestion, String)>>>;

fn answering(back: Option<Resolve>) -> (OpCtl, Asked) {
    let asked = Asked::default();
    (OpCtl::answering_back(back, asked.clone()), asked)
}

/// F4: received, its edition's folder and copy.
fn edit(s: &Setup) -> (PathBuf, PathBuf) {
    let work = Work::ReceiveToEdit {
        file: at(FILE),
        size: 9,
    };
    let outcome = s.ops.run(&work, &ctl());
    let copy = outcome.copy.expect("a copy to change");
    (copy.parent().unwrap().to_path_buf(), copy)
}

fn send_back(s: &Setup, dir: &Path, ctl: &OpCtl) -> Outcome {
    let work = Work::SendBack {
        edition: dir.to_path_buf(),
        file: at(FILE),
    };
    s.ops.run(&work, ctl)
}

/// The old files put aside on the server.
fn olds(s: &Setup) -> Vec<String> {
    s.server
        .paths()
        .into_iter()
        .filter(|p| p.ends_with("-ancien"))
        .collect()
}

#[test]
fn f4_receives_a_writable_copy_whose_journal_is_written_before_it_opens() {
    let s = setup("receive");
    let (dir, copy) = edit(&s);
    assert!(copy.starts_with(&s.root));
    assert_eq!(copy.file_name().unwrap(), "nginx.conf");
    assert_eq!(std::fs::read(&copy).unwrap(), b"worker 1;");
    assert!(!std::fs::metadata(&copy).unwrap().permissions().readonly());
    let journal = Journal::read(&dir).expect("the journal, written before the editor opens");
    assert_eq!(journal.connection, ConnectionId::Saved(1));
    assert_eq!(journal.remote, FILE);
    assert_eq!(journal.copy, "nginx.conf");
    assert_eq!(journal.received_size, 9);
    assert_eq!(journal.last, None);
    // (held by this Hold while it runs)
    assert_eq!(edition_of(&s.ops, &copy), Some(dir));
}

#[test]
fn a_reception_that_fails_leaves_no_edition() {
    let s = setup("fails");
    let work = Work::ReceiveToEdit {
        file: at("/etc/nginx/gone.conf"),
        size: 0,
    };
    let outcome = s.ops.run(&work, &ctl());
    assert_eq!(outcome.copy, None);
    assert_eq!(outcome.failed.len(), 1);
    let left: Vec<_> = std::fs::read_dir(&s.root).unwrap().flatten().collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_save_sends_the_copy_back_and_keeps_the_old_file_aside() {
    let s = setup("sends");
    let (dir, copy) = edit(&s);
    std::fs::write(&copy, b"worker 4;").unwrap();
    let (ctl, asked) = answering(None);
    let outcome = send_back(&s, &dir, &ctl);
    assert_eq!(outcome.send_back, Some(SendBackEnd::Sent { to: at(FILE) }));
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert!(
        asked.lock().unwrap().is_empty(),
        "nothing changed on the server: no question"
    );
    assert_eq!(s.server.file(FILE).unwrap(), b"worker 4;");
    let olds = olds(&s);
    assert_eq!(olds.len(), 1);
    assert_eq!(s.server.file(&olds[0]).unwrap(), b"worker 1;");
    let journal = Journal::read(&dir).unwrap();
    let last = journal.last.clone().unwrap();
    assert_eq!(last.state, SendState::Sent);
    assert_eq!(journal.sends, 1);
    assert_eq!(journal.kept, olds);
    // (and listed in « Anciens fichiers gardés »)
    assert_eq!(outcome.kept_old, vec![at(&olds[0])]);
    assert!(!dir.join(SNAPSHOT).exists());
    // (sent as it is: the edition may go)
    assert!(journal.settled(&crate::edition::hash_file(&copy).unwrap().0));
}

/// review-qa M2: a server's file named like one of Hold's own files in the edition's folder
/// (the send's snapshot, the journal or its write beside, the lock) gets its copy under another
/// name, so the send or the journal never overwrites the changes.
#[test]
fn a_file_named_like_hold_s_own_files_keeps_its_changes() {
    for (i, name) in [".renvoi", "edition.json.new", "Edition.JSON", ".instance"]
        .into_iter()
        .enumerate()
    {
        let s = setup(&format!("own-name-{i}"));
        let file = format!("/etc/nginx/{name}");
        s.server.put(&file, b"worker 1;");
        let work = Work::ReceiveToEdit {
            file: at(&file),
            size: 9,
        };
        let outcome = s.ops.run(&work, &ctl());
        assert!(outcome.failed.is_empty(), "{name}: {:?}", outcome.failed);
        let copy = outcome.copy.expect("a copy to change");
        assert_eq!(copy.file_name().unwrap(), &*format!("_{name}"));
        let dir = copy.parent().unwrap().to_path_buf();
        assert_eq!(std::fs::read(&copy).unwrap(), b"worker 1;", "{name}");
        assert_eq!(Journal::read(&dir).unwrap().copy, format!("_{name}"));
        std::fs::write(&copy, b"worker 4;").unwrap();
        let work = Work::SendBack {
            edition: dir.clone(),
            file: at(&file),
        };
        let (ctl, _) = answering(None);
        let outcome = s.ops.run(&work, &ctl);
        assert_eq!(
            outcome.send_back,
            Some(SendBackEnd::Sent { to: at(&file) }),
            "{name}"
        );
        assert_eq!(std::fs::read(&copy).unwrap(), b"worker 4;", "{name}");
        assert_eq!(s.server.file(&file).unwrap(), b"worker 4;", "{name}");
    }
}

#[test]
fn a_save_of_what_was_sent_or_received_sends_nothing() {
    let s = setup("nothing");
    let (dir, copy) = edit(&s);
    let (ctl, _) = answering(None);
    assert_eq!(
        send_back(&s, &dir, &ctl).send_back,
        Some(SendBackEnd::Nothing)
    );
    std::fs::write(&copy, b"worker 2;").unwrap();
    send_back(&s, &dir, &ctl);
    assert_eq!(
        send_back(&s, &dir, &ctl).send_back,
        Some(SendBackEnd::Nothing)
    );
    assert_eq!(olds(&s).len(), 1, "one send, one old");
}

#[test]
fn each_save_checks_the_server_against_the_last_send_not_the_reception() {
    let s = setup("again");
    let (dir, copy) = edit(&s);
    let (ctl, asked) = answering(None);
    for n in 2..5 {
        std::fs::write(&copy, format!("worker {n};")).unwrap();
        let outcome = send_back(&s, &dir, &ctl);
        assert!(matches!(outcome.send_back, Some(SendBackEnd::Sent { .. })));
    }
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(s.server.file(FILE).unwrap(), b"worker 4;");
    assert_eq!(olds(&s).len(), 3, "one old kept by send");
    assert_eq!(Journal::read(&dir).unwrap().sends, 3);
}

#[test]
fn a_file_changed_on_the_server_asks_and_annuler_sends_nothing_and_keeps_it_to_send() {
    let s = setup("changed");
    let (dir, copy) = edit(&s);
    s.server.put(FILE, b"worker 9; # the other's");
    std::fs::write(&copy, b"worker 4;").unwrap();
    let (ctl, asked) = answering(None);
    let outcome = send_back(&s, &dir, &ctl);
    assert_eq!(outcome.send_back, Some(SendBackEnd::Declined));
    assert!(outcome.cancelled, "its card says « non renvoyé »");
    assert!(outcome.failed.is_empty());
    assert_eq!(
        *asked.lock().unwrap(),
        vec![(SendBackQuestion::Changed, "nginx (2).conf".to_string())]
    );
    assert_eq!(s.server.file(FILE).unwrap(), b"worker 9; # the other's");
    assert!(olds(&s).is_empty());
    let journal = Journal::read(&dir).unwrap();
    assert_eq!(journal.last.as_ref().unwrap().state, SendState::ToSend);
    // (the next save asks again)
    let (ctl, asked) = answering(None);
    send_back(&s, &dir, &ctl);
    assert_eq!(asked.lock().unwrap().len(), 1);
    // (and Hold ending keeps the edition: nothing is lost)
    let held = lock(&s.ops.held).remove(&dir).unwrap();
    assert!(matches!(held.finish(), Finished::Kept(_)));
    assert_eq!(std::fs::read(&copy).unwrap(), b"worker 4;");
}

#[test]
fn replace_anyway_sends_and_keeps_the_other_s_file_aside() {
    let s = setup("replace");
    let (dir, copy) = edit(&s);
    s.server.put(FILE, b"worker 9; # the other's");
    std::fs::write(&copy, b"worker 4;").unwrap();
    let (ctl, _) = answering(Some(Resolve::Replace));
    let outcome = send_back(&s, &dir, &ctl);
    assert_eq!(outcome.send_back, Some(SendBackEnd::Sent { to: at(FILE) }));
    assert_eq!(s.server.file(FILE).unwrap(), b"worker 4;");
    let olds = olds(&s);
    assert_eq!(olds.len(), 1);
    assert_eq!(s.server.file(&olds[0]).unwrap(), b"worker 9; # the other's");
}

#[test]
fn keep_both_sends_under_a_free_name_where_the_next_saves_go() {
    let s = setup("both");
    let (dir, copy) = edit(&s);
    s.server.put(FILE, b"worker 9; # the other's");
    std::fs::write(&copy, b"worker 4;").unwrap();
    let (ctl, _) = answering(Some(Resolve::KeepBoth));
    let outcome = send_back(&s, &dir, &ctl);
    let both = "/etc/nginx/nginx (2).conf";
    assert_eq!(outcome.send_back, Some(SendBackEnd::Sent { to: at(both) }));
    assert_eq!(s.server.file(FILE).unwrap(), b"worker 9; # the other's");
    assert_eq!(s.server.file(both).unwrap(), b"worker 4;");
    assert!(olds(&s).is_empty(), "nothing replaced");
    assert_eq!(Journal::read(&dir).unwrap().remote, both);
    // (the next save goes there, the other's file untouched, without a question)
    std::fs::write(&copy, b"worker 5;").unwrap();
    let (ctl, asked) = answering(None);
    send_back(&s, &dir, &ctl);
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(s.server.file(both).unwrap(), b"worker 5;");
    assert_eq!(s.server.file(FILE).unwrap(), b"worker 9; # the other's");
}

#[test]
fn a_file_over_16_mb_with_no_hash_from_the_server_asks_at_each_send() {
    let s = setup("big");
    let big = vec![b'x'; usize::try_from(REREAD_MAX).unwrap() + 1];
    s.server.put(FILE, &big);
    let (dir, copy) = edit(&s);
    assert_eq!(Journal::read(&dir).unwrap().received, Identity::Unknown);
    std::fs::write(&copy, b"small now").unwrap();
    let (ctl, asked) = answering(Some(Resolve::Replace));
    let outcome = send_back(&s, &dir, &ctl);
    assert!(matches!(outcome.send_back, Some(SendBackEnd::Sent { .. })));
    assert_eq!(asked.lock().unwrap()[0].0, SendBackQuestion::CannotKnow);
    assert_eq!(s.server.file(FILE).unwrap(), b"small now");
}

#[test]
fn a_server_that_gives_hashes_is_checked_by_them_whatever_the_size() {
    let s = setup("checks");
    s.server.set_checks(true);
    let big = vec![b'x'; usize::try_from(REREAD_MAX).unwrap() + 1];
    s.server.put(FILE, &big);
    let (dir, copy) = edit(&s);
    std::fs::write(&copy, b"small now").unwrap();
    let (ctl, asked) = answering(None);
    let outcome = send_back(&s, &dir, &ctl);
    assert!(matches!(outcome.send_back, Some(SendBackEnd::Sent { .. })));
    assert!(asked.lock().unwrap().is_empty());
}

#[test]
fn a_cut_connection_sends_nothing_and_keeps_the_change_to_send() {
    let s = setup("cut");
    let (dir, copy) = edit(&s);
    std::fs::write(&copy, b"worker 4;").unwrap();
    s.server.cut_at(3);
    let (ctl, _) = answering(None);
    let outcome = send_back(&s, &dir, &ctl);
    assert_eq!(outcome.send_back, None);
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(outcome.failed[0].name, "nginx.conf");
    let journal = Journal::read(&dir).unwrap();
    assert_eq!(journal.last.as_ref().unwrap().state, SendState::ToSend);
    assert_eq!(std::fs::read(&copy).unwrap(), b"worker 4;");
    assert!(!dir.join(SNAPSHOT).exists());
    let held = lock(&s.ops.held).remove(&dir).unwrap();
    assert!(matches!(held.finish(), Finished::Kept(_)));
}

#[test]
fn a_send_left_halfway_keeps_the_edition_for_the_next_start() {
    let s = setup("halfway");
    let (dir, copy) = edit(&s);
    // (Hold ended during a send: what it took of the copy is still there)
    std::fs::write(dir.join(SNAPSHOT), b"worker 4;").unwrap();
    let held = lock(&s.ops.held).remove(&dir).unwrap();
    assert!(matches!(held.finish(), Finished::Kept(_)));
    assert!(copy.exists());
}

/// PR 8b2: an edition an earlier Hold left changed and not sent back is what the start finds
/// for « Modifications non renvoyées »; once sent from there, its folder goes.
#[test]
fn the_start_finds_an_edition_left_unsent_and_its_send_from_there_removes_it() {
    let s = setup("unsent");
    let (dir, copy) = edit(&s);
    std::fs::write(&copy, b"worker 4;").unwrap();
    // (Hold ended: the folder is no longer held)
    drop(lock(&s.ops.held).remove(&dir));
    let found = s.ops.unsent();
    assert_eq!(found.len(), 1, "{found:?}");
    let f = &found[0];
    assert_eq!(f.dir, dir);
    let e = f.edition.as_ref().expect("its journal reads");
    assert_eq!(e.connection, ConnectionId::Saved(1));
    assert_eq!(e.remote, FILE);
    assert_eq!(e.copy, "nginx.conf");
    assert!(!e.maybe_sent);
    assert_eq!(f.files.len(), 1);
    assert_eq!(f.files[0].0, "nginx.conf");
    // « Renvoyer… »: sent, then settled
    let (ctl, _) = answering(None);
    let outcome = send_back(&s, &dir, &ctl);
    assert_eq!(outcome.send_back, Some(SendBackEnd::Sent { to: at(FILE) }));
    s.ops.unsent_settle(&dir);
    assert!(!dir.exists(), "sent as it is: the edition goes");
    assert_eq!(s.server.file(FILE).unwrap(), b"worker 4;");
}

/// A folder held by a running Hold is not ours to settle; one without a journal is kept.
#[test]
fn settling_leaves_what_is_held_or_has_no_journal() {
    let s = setup("unsettled");
    let (dir, _) = edit(&s);
    s.ops.unsent_settle(&dir);
    assert!(dir.exists(), "held by this Hold");
    drop(lock(&s.ops.held).remove(&dir));
    std::fs::remove_file(dir.join(crate::edition::JOURNAL)).unwrap();
    s.ops.unsent_settle(&dir);
    assert!(dir.exists(), "no journal: kept");
    let found = s.ops.unsent();
    assert_eq!(found.len(), 1);
    assert!(found[0].edition.is_none());
}
