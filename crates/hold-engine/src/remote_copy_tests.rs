use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::ListError;
use hold_core::ops::queue::Lanes;
use hold_core::ops::{Done, Mode, OnConflict, Outcome, Resolve, Source, Work};
use hold_core::remote::{Connection, ConnectionId, Health, RemoteKind, RemoteLocation};

use super::*;
use crate::lister::DirSource;
use crate::ops::OpSource;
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

/// The disk's own operations: what they were asked; a recycling or a deletion is done.
#[derive(Default)]
struct Disk {
    ran: Mutex<Vec<Work>>,
}

impl OpSource for Disk {
    fn lanes(&self, _: &[PathBuf]) -> Lanes {
        Lanes::default()
    }
    fn run(&self, work: &Work, _: &OpCtl) -> Outcome {
        self.ran.lock().unwrap().push(work.clone());
        if let Work::Recycle { sources } | Work::Delete { sources, .. } = work {
            for s in sources {
                let _ = fs::remove_file(&s.path).or_else(|_| fs::remove_dir_all(&s.path));
            }
        }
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

/// A folder of its own on this PC, emptied.
fn scratch_dir(name: &str) -> PathBuf {
    // (a number of its own: two tests of one name never share a folder, nor delete it under
    // each other when they run at once)
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "hold-remote-copy-{name}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct Setup {
    ops: RemoteOps,
    server: Arc<MemoryRemote>,
    disk: Arc<Disk>,
}

fn setup() -> Setup {
    let server = Arc::new(MemoryRemote::new(&[]));
    server.put_dir("/srv");
    server.set_checks(true);
    let dirs = Arc::new(RemoteDirs::new(Arc::new(NoDirs), server.clone()));
    let vps = Connection::new(ConnectionId::Saved(1), "vps-prod", RemoteKind::Sftp);
    dirs.open(&Access::direct(&vps, None, None), 1, &mut |_| {})
        .unwrap();
    let disk = Arc::new(Disk::default());
    let mut ops = RemoteOps::new(disk.clone(), dirs);
    // (a cut mends itself while Hold waits)
    let mending = server.clone();
    ops.pause = Box::new(move |_| mending.set_health(Health::Open));
    ops.waits = vec![Duration::ZERO; 3];
    Setup { ops, server, disk }
}

fn ctl() -> OpCtl {
    OpCtl::answering(|_| Vec::new())
}

fn transfer(mode: Mode, from: PathBuf, name: &str, dest: PathBuf, rule: OnConflict) -> Work {
    Work::Transfer {
        mode,
        sources: vec![Source {
            path: from,
            name: name.into(),
            is_dir: false,
        }],
        dest,
        folder: true,
        on_conflict: rule,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    }
}

/// What the server holds in `/srv`, but Hold's own names.
fn temps(server: &MemoryRemote) -> Vec<String> {
    server
        .paths()
        .into_iter()
        .filter(|p| p.contains(".hold-") && !p.ends_with("-ancien"))
        .collect()
}

const BYTES: usize = 300 * 1024;

fn content() -> Vec<u8> {
    (0..BYTES).map(|i| (i % 251) as u8).collect()
}

#[test]
fn a_file_sent_with_check_file_is_verified_and_leaves_no_temporary_name() {
    let s = setup();
    let dir = scratch_dir("send");
    fs::write(dir.join("rapport.pdf"), content()).unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("rapport.pdf"),
        "rapport.pdf",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert!(outcome.verified);
    assert!(matches!(outcome.done[..], [Done::Copied { .. }]));
    assert_eq!(s.server.file("/srv/rapport.pdf").unwrap(), content());
    assert!(temps(&s.server).is_empty());
}

#[test]
fn without_check_file_it_is_only_copied() {
    let s = setup();
    s.server.set_checks(false);
    let dir = scratch_dir("copied");
    fs::write(dir.join("a.txt"), b"abc").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty());
    assert!(!outcome.verified, "compared by its size alone: « copié »");
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"abc");
}

#[test]
fn a_file_sent_keeps_its_date_where_the_server_sets_dates() {
    let s = setup();
    s.server.set_dates(true);
    let dir = scratch_dir("dated");
    let file = dir.join("a.txt");
    fs::write(&file, b"abc").unwrap();
    let date = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(date)
        .unwrap();
    let work = transfer(Mode::Copy, file, "a.txt", at("/srv"), OnConflict::Ask);
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.modified("/srv/a.txt"), Some(1_700_000_000_000));

    // a server that cannot (no MFMT): copied all the same, its date its own
    s.server.set_dates(false);
    fs::write(dir.join("b.txt"), b"def").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("b.txt"),
        "b.txt",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/b.txt").unwrap(), b"def");
    assert_eq!(s.server.modified("/srv/b.txt"), None);
}

#[test]
fn a_cut_send_resumes_when_the_hashes_are_equal() {
    let s = setup();
    let dir = scratch_dir("resume");
    fs::write(dir.join("big.bin"), content()).unwrap();
    s.server.cut_at(100 * 1024);
    let work = transfer(
        Mode::Copy,
        dir.join("big.bin"),
        "big.bin",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(outcome.restarted, 0, "resumed where it was cut");
    assert!(outcome.verified);
    assert_eq!(s.server.file("/srv/big.bin").unwrap(), content());
    assert!(temps(&s.server).is_empty());
}

#[test]
fn a_cut_send_without_check_file_starts_again_from_zero() {
    let s = setup();
    s.server.set_checks(false);
    let dir = scratch_dir("restart");
    fs::write(dir.join("big.bin"), content()).unwrap();
    s.server.cut_at(100 * 1024);
    let work = transfer(
        Mode::Copy,
        dir.join("big.bin"),
        "big.bin",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(outcome.restarted, 1, "« repris depuis le début »");
    assert_eq!(s.server.file("/srv/big.bin").unwrap(), content());
    assert!(
        temps(&s.server).is_empty(),
        "the first temporary one is gone too"
    );
}

#[test]
fn replacing_on_the_server_keeps_the_old_file_aside() {
    let s = setup();
    s.server.put("/srv/rapport.pdf", b"ancien");
    let dir = scratch_dir("replace");
    fs::write(dir.join("rapport.pdf"), b"nouveau").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("rapport.pdf"),
        "rapport.pdf",
        at("/srv"),
        OnConflict::Replace,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/rapport.pdf").unwrap(), b"nouveau");
    assert_eq!(outcome.kept_old.len(), 1);
    let old = RemoteLocation::from_path(&outcome.kept_old[0])
        .unwrap()
        .path;
    assert!(
        old.starts_with("/srv/.rapport.pdf.hold-") && old.ends_with("-ancien"),
        "{old}"
    );
    assert_eq!(
        s.server.file(&old).unwrap(),
        b"ancien",
        "never deleted alone"
    );
}

#[test]
fn a_server_that_overwrites_is_checked_before_the_last_rename() {
    let s = setup();
    s.server.set_overwrites(true);
    s.server.put("/srv/a.txt", b"there");
    let dir = scratch_dir("overwrites");
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let keep = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::KeepBoth,
    );
    let outcome = s.ops.run(&keep, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"there");
    assert_eq!(s.server.file("/srv/a (2).txt").unwrap(), b"mine");
}

#[test]
fn a_conflict_asked_is_answered_by_the_view() {
    let s = setup();
    s.server.put("/srv/a.txt", b"there");
    let dir = scratch_dir("ask");
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Ask,
    );
    let asked = Arc::new(Mutex::new(0));
    let count = asked.clone();
    let ctl = OpCtl::answering(move |list| {
        *count.lock().unwrap() += list.len();
        list.iter()
            .map(|c| (hold_core::path::join(&c.folder, &c.name), Resolve::Skip))
            .collect()
    });
    let outcome = s.ops.run(&work, &ctl);
    assert_eq!(*asked.lock().unwrap(), 1);
    assert_eq!(outcome.skipped, 1);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"there");
}

#[test]
fn a_received_file_is_verified_and_never_resumed() {
    let s = setup();
    s.server.put("/srv/big.bin", &content());
    let dir = scratch_dir("receive");
    s.server.cut_at(100 * 1024);
    let work = transfer(
        Mode::Copy,
        at("/srv/big.bin"),
        "big.bin",
        dir.clone(),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(outcome.restarted, 1, "a reception starts again");
    assert!(outcome.verified);
    assert_eq!(fs::read(dir.join("big.bin")).unwrap(), content());
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "no temporary file left"
    );
}

#[test]
fn replacing_on_the_disk_sends_the_old_file_to_the_recycle_bin() {
    let s = setup();
    s.server.put("/srv/a.txt", b"new");
    let dir = scratch_dir("bin");
    fs::write(dir.join("a.txt"), b"old").unwrap();
    let work = transfer(
        Mode::Copy,
        at("/srv/a.txt"),
        "a.txt",
        dir.clone(),
        OnConflict::Replace,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert!(matches!(
        s.disk.ran.lock().unwrap()[..],
        [Work::Recycle { .. }]
    ));
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"new");
}

#[test]
fn a_move_from_the_server_keeps_its_sources() {
    let s = setup();
    s.server.put("/srv/a.txt", b"a");
    let dir = scratch_dir("move-from");
    let work = transfer(
        Mode::Move,
        at("/srv/a.txt"),
        "a.txt",
        dir.clone(),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(outcome.kept_sources, vec![at("/srv/a.txt")]);
    assert!(matches!(outcome.done[..], [Done::Copied { .. }]));
    assert_eq!(
        s.server.file("/srv/a.txt").unwrap(),
        b"a",
        "decision 13: not deleted alone"
    );
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"a");
}

#[test]
fn a_move_from_the_disk_deletes_the_source_once_copied() {
    let s = setup();
    let dir = scratch_dir("move-to");
    fs::write(dir.join("a.txt"), b"a").unwrap();
    let work = transfer(
        Mode::Move,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert!(matches!(outcome.done[..], [Done::Moved { .. }]));
    assert!(outcome.kept_sources.is_empty());
    assert!(matches!(
        s.disk.ran.lock().unwrap()[..],
        [Work::Delete { .. }]
    ));
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"a");
}

#[test]
fn between_two_servers_the_bytes_pass_through_a_scratch_folder_emptied_after() {
    let s = setup();
    s.server.put("/srv/a.txt", b"a");
    s.server.put_dir("/autre");
    let dir = scratch_dir("relay");
    fs::create_dir_all(dir.join(format!("{SCRATCH_PREFIX}orphelin"))).unwrap();
    let ops = s.ops.with_scratch(Scratch {
        dir: dir.clone(),
        free: Box::new(|_| Some(u64::MAX)),
    });
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        0,
        "an orphan of an earlier run is gone"
    );
    let work = transfer(
        Mode::Copy,
        at("/srv/a.txt"),
        "a.txt",
        at("/autre"),
        OnConflict::Ask,
    );
    let outcome = ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/autre/a.txt").unwrap(), b"a");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn between_two_servers_the_room_on_this_pc_is_asked_about_first() {
    let s = setup();
    s.server.put("/srv/a.txt", b"abc");
    s.server.put_dir("/autre");
    let dir = scratch_dir("room");
    let looked = Arc::new(Mutex::new(0));
    let count = looked.clone();
    let ops = s.ops.with_scratch(Scratch {
        dir: dir.clone(),
        free: Box::new(move |_| {
            *count.lock().unwrap() += 1;
            Some(1)
        }),
    });
    // (the view answers « Copier quand même »)
    let work = transfer(
        Mode::Copy,
        at("/srv/a.txt"),
        "a.txt",
        at("/autre"),
        OnConflict::Ask,
    );
    let outcome = ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(*looked.lock().unwrap(), 1, "looked at before storing");
    assert_eq!(s.server.file("/autre/a.txt").unwrap(), b"abc");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn a_folder_is_sent_with_what_it_holds() {
    let s = setup();
    let dir = scratch_dir("folder");
    fs::create_dir_all(dir.join("site/css")).unwrap();
    fs::write(dir.join("site/index.html"), b"<html>").unwrap();
    fs::write(dir.join("site/css/a.css"), b"a{}").unwrap();
    let work = Work::Transfer {
        mode: Mode::Copy,
        sources: vec![Source {
            path: dir.join("site"),
            name: "site".into(),
            is_dir: true,
        }],
        dest: at("/srv"),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    };
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/site/index.html").unwrap(), b"<html>");
    assert_eq!(s.server.file("/srv/site/css/a.css").unwrap(), b"a{}");
    assert!(matches!(&outcome.done[..], [Done::Copied { to, .. }] if *to == at("/srv/site")));
}

#[test]
fn a_file_changed_since_the_question_is_asked_about_again() {
    let s = setup();
    s.server.put("/srv/a.txt", b"there");
    let dir = scratch_dir("changed");
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Ask,
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (seen, server) = (asked.clone(), s.server.clone());
    let ctl = OpCtl::answering(move |list| {
        let mut seen = seen.lock().unwrap();
        seen.push(list[0].existing.size);
        // (the first answer: another client writes while it is copied)
        let r = if seen.len() == 1 {
            server.put("/srv/a.txt", b"written meanwhile");
            Resolve::Replace
        } else {
            Resolve::Skip
        };
        list.iter()
            .map(|c| (hold_core::path::join(&c.folder, &c.name), r.clone()))
            .collect()
    });
    let outcome = s.ops.run(&work, &ctl);
    assert_eq!(
        *asked.lock().unwrap(),
        vec![5, 17],
        "asked again with what is there now"
    );
    assert_eq!(outcome.skipped, 1);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"written meanwhile");
    assert!(outcome.kept_old.is_empty());
    assert!(temps(&s.server).is_empty());
}

#[test]
fn a_send_cut_for_good_leaves_its_journal_for_the_reconnection() {
    let mut s = setup();
    s.ops.waits = Vec::new(); // (no try left: the cut stays)
    let journals = scratch_dir("journals");
    let ops = s.ops.with_journals(journals.clone());
    let dir = scratch_dir("cut-for-good");
    fs::write(dir.join("big.bin"), content()).unwrap();
    s.server.cut_at(100 * 1024);
    let work = transfer(
        Mode::Copy,
        dir.join("big.bin"),
        "big.bin",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = ops.run(&work, &ctl());
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(
        fs::read_dir(&journals).unwrap().count(),
        1,
        "noted before it was written"
    );

    s.server.set_health(Health::Open);
    let found = ops.reconcile(RemoteKind::Sftp, ConnectionId::Saved(1));
    assert!(
        matches!(
            &found[..],
            [crate::remote_journal::Reconciled::NotPublished { temp: Some(_), .. }]
        ),
        "{found:?}"
    );
    assert!(s.server.file("/srv/big.bin").is_none());
    assert_eq!(fs::read_dir(&journals).unwrap().count(), 0);
}

#[test]
fn a_finished_send_leaves_no_journal() {
    let s = setup();
    let journals = scratch_dir("journals-done");
    let ops = s.ops.with_journals(journals.clone());
    let dir = scratch_dir("send-journal");
    fs::write(dir.join("a.txt"), b"a").unwrap();
    s.server.put("/srv/a.txt", b"old");
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Replace,
    );
    let outcome = ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(fs::read_dir(&journals).unwrap().count(), 0);
}

#[test]
fn a_skipped_file_does_not_stop_the_folders_after_it() {
    // (review-qa's C4, as it found it)
    let s = setup();
    let dir = scratch_dir("review-skip");
    fs::create_dir_all(dir.join("site/z")).unwrap();
    for i in 0..8 {
        fs::write(dir.join(format!("site/a{i}.txt")), b"new").unwrap();
        s.server.put(&format!("/srv/site/a{i}.txt"), b"old");
    }
    fs::write(dir.join("site/z/b.txt"), b"b").unwrap();
    let work = Work::Transfer {
        mode: Mode::Copy,
        sources: vec![Source {
            path: dir.join("site"),
            name: "site".into(),
            is_dir: true,
        }],
        dest: at("/srv"),
        folder: true,
        on_conflict: OnConflict::Skip,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    };
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/site/z/b.txt").unwrap(), b"b");
    assert_eq!(outcome.skipped, 8);
    assert_eq!(s.server.file("/srv/site/a0.txt").unwrap(), b"old");
}

#[test]
fn a_folder_sent_leaves_what_a_ctrl_z_checks_before_deleting_it() {
    // (review-qa's C5: without it, the undo had nothing to know the folder by)
    let s = setup();
    let dir = scratch_dir("sent-folder");
    fs::create_dir_all(dir.join("site")).unwrap();
    fs::write(dir.join("site/a.txt"), b"a").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("site"),
        "site",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    let site = at("/srv/site");
    assert!(
        outcome
            .seen
            .iter()
            .any(|(p, stamp)| *p == site && stamp.dir),
        "{:?}",
        outcome.seen
    );
}

#[test]
fn ctrl_z_of_a_folder_sent_deletes_what_it_put_there_and_it_only_once_empty() {
    // (review-qa's C5: a folder sent was never known again, its undo blocked for ever)
    let s = setup();
    let dir = scratch_dir("sent-undo");
    fs::create_dir_all(dir.join("site/z")).unwrap();
    fs::write(dir.join("site/a.txt"), b"a").unwrap();
    fs::write(dir.join("site/z/b.txt"), b"b").unwrap();
    let send = |s: &Setup| {
        let work = transfer(
            Mode::Copy,
            dir.join("site"),
            "site",
            at("/srv"),
            OnConflict::Ask,
        );
        let outcome = s.ops.run(&work, &ctl());
        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        Work::Steps(hold_core::ops::undo::inverse(&outcome.done, &outcome.seen))
    };
    // as it was left: all of it goes
    let undo = send(&s);
    let outcome = s.ops.run(&undo, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(outcome.changed, 0);
    assert!(
        !s.server.paths().iter().any(|p| p.starts_with("/srv/site")),
        "{:?}",
        s.server.paths()
    );
    // something put there since, and a file changed: they stay, and the folders that hold them
    let undo = send(&s);
    s.server.put("/srv/site/z/theirs.txt", b"t");
    s.server.put("/srv/site/a.txt", b"changed since");
    let outcome = s.ops.run(&undo, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert!(outcome.changed > 0);
    assert_eq!(s.server.file("/srv/site/z/b.txt"), None);
    assert_eq!(
        s.server.file("/srv/site/z/theirs.txt").as_deref(),
        Some(&b"t"[..])
    );
    assert_eq!(
        s.server.file("/srv/site/a.txt").as_deref(),
        Some(&b"changed since"[..])
    );
}

#[test]
fn a_link_to_a_folder_on_the_server_is_never_gone_into_by_a_copy() {
    // (review-qa's C3: `loop -> ..` went down for ever, `data -> /` brought the whole tree)
    let s = setup();
    s.server.put_dir("/srv/app");
    s.server.put("/srv/app/a.txt", b"a");
    s.server.put_dir("/srv/elsewhere");
    s.server.put("/srv/elsewhere/secret.txt", b"s");
    s.server.put_link("/srv/app/loop", "/srv/app");
    s.server.put_link("/srv/app/data", "/srv/elsewhere");
    s.server
        .put_link("/srv/app/conf", "/srv/elsewhere/secret.txt");
    let file = |n: &str| Entry::new(n, EntryKind::File, 1, 0, 0);
    let folder = |n: &str| Entry::new(n, EntryKind::Dir, 0, 0, 0);
    s.server.folder(
        "/srv/app",
        vec![file("a.txt"), folder("loop"), folder("data"), file("conf")],
    );
    s.server.folder("/srv/elsewhere", vec![file("secret.txt")]);
    let dest = scratch_dir("links");
    let work = transfer(
        Mode::Copy,
        at("/srv/app"),
        "app",
        dest.clone(),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(fs::read(dest.join("app/a.txt")).unwrap(), b"a");
    // (a link to a file: the file)
    assert_eq!(fs::read(dest.join("app/conf")).unwrap(), b"s");
    assert!(!dest.join("app/loop").exists());
    assert!(!dest.join("app/data").exists());
    assert_eq!(outcome.links, 2, "« 2 liens ignorés »");
}

/// A server that publishes in place (an S3) guaranteeing `conditions`, `/srv/a.txt` there.
fn in_place(conditions: crate::remote::Conditions) -> Setup {
    let s = setup();
    s.server.set_in_place(true);
    s.server.set_conditions(conditions);
    s.server.put("/srv/a.txt", b"there");
    s
}

/// Copies `a.txt` (`mine`) to `/srv`, `rule` for its name taken; what it says.
fn send_a(s: &Setup, name: &str, rule: OnConflict) -> Outcome {
    let dir = scratch_dir(name);
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(Mode::Copy, dir.join("a.txt"), "a.txt", at("/srv"), rule);
    s.ops.run(&work, &ctl())
}

#[test]
fn in_place_a_new_file_goes_under_its_name_with_no_temporary_one() {
    let s = in_place(crate::remote::Conditions::default());
    s.server.put("/srv/a.txt", b"x");
    let dir = scratch_dir("in-place-new");
    fs::write(dir.join("b.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("b.txt"),
        "b.txt",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/b.txt").unwrap(), b"mine");
    assert_eq!(s.server.paths(), ["/srv", "/srv/a.txt", "/srv/b.txt"]);
}

#[test]
fn in_place_with_if_match_the_file_is_replaced_in_one_go() {
    let s = in_place(crate::remote::Conditions {
        if_match: true,
        versions: false,
    });
    let outcome = send_a(&s, "in-place-match", OnConflict::Replace);
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"mine");
    // (nothing put aside: the server has no rename that keeps it)
    assert!(outcome.kept_old.is_empty());
    assert_eq!(s.server.paths(), ["/srv", "/srv/a.txt"]);
}

#[test]
fn in_place_a_write_between_the_control_and_the_action_is_refused() {
    let s = in_place(crate::remote::Conditions {
        if_match: true,
        versions: false,
    });
    // (a second client writes, same size: only the ETag tells)
    s.server.write_before_put(b"THERE");
    let dir = scratch_dir("in-place-race");
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Replace,
    );
    let asked = Arc::new(Mutex::new(0));
    let count = asked.clone();
    let ctl = OpCtl::answering(move |list| {
        *count.lock().unwrap() += list.len();
        list.iter()
            .map(|c| (hold_core::path::join(&c.folder, &c.name), Resolve::Skip))
            .collect()
    });
    let outcome = s.ops.run(&work, &ctl);
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(*asked.lock().unwrap(), 1, "asked again, as the spec says");
    assert_eq!(
        s.server.file("/srv/a.txt").unwrap(),
        b"THERE",
        "theirs kept"
    );
}

#[test]
fn in_place_without_if_match_a_bucket_with_versions_is_replaced() {
    let s = in_place(crate::remote::Conditions {
        if_match: false,
        versions: true,
    });
    let outcome = send_a(&s, "in-place-versions", OnConflict::Replace);
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"mine");
}

/// Not confirmed (a quiet copy, which asks nothing): nothing is replaced.
#[test]
fn in_place_without_conditions_nor_versions_nothing_is_replaced() {
    let s = in_place(crate::remote::Conditions::default());
    let dir = scratch_dir("in-place-no-conditions");
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Replace,
    );
    let outcome = s.ops.run(&work, &OpCtl::answering_as(true, |_| Vec::new()));
    assert_eq!(outcome.failed.len(), 1, "{:?}", outcome.failed);
    assert_eq!(
        outcome.failed[0].message,
        RemoteError::Unsupported.message()
    );
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"there");
}

#[test]
fn a_send_made_whose_answer_was_lost_is_done_not_taken() {
    let s = in_place(crate::remote::Conditions::default());
    s.server.set_checks(true);
    s.server.lose_next_answer();
    let dir = scratch_dir("in-place-answer-lost");
    fs::write(dir.join("b.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("b.txt"),
        "b.txt",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    // (the retry finds its own bytes there: never « le nom est déjà pris »)
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/b.txt").unwrap(), b"mine");
}

/// Copies `big.bin` to an S3 in memory cut after 100 Kio, which keeps what the cut left (an
/// upload in parts) when `keep`, and abandons it meanwhile when `forget`.
fn in_place_cut_send(name: &str, keep: bool, forget: bool) -> (Setup, Outcome) {
    let mut s = setup();
    s.server.set_in_place(true);
    s.server.set_resumes(keep);
    if forget {
        let server = s.server.clone();
        s.ops.pause = Box::new(move |_| {
            server.drop_kept();
            server.set_health(Health::Open);
        });
    }
    let dir = scratch_dir(name);
    fs::write(dir.join("big.bin"), content()).unwrap();
    s.server.cut_at(100 * 1024);
    let work = transfer(
        Mode::Copy,
        dir.join("big.bin"),
        "big.bin",
        at("/srv"),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    (s, outcome)
}

#[test]
fn in_place_a_cut_upload_goes_on_from_what_the_server_kept() {
    let (s, outcome) = in_place_cut_send("in-place-resume", true, false);
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(outcome.restarted, 0, "resumed where it was cut");
    assert_eq!(s.server.file("/srv/big.bin").unwrap(), content());
    assert_eq!(
        s.server.paths(),
        ["/srv", "/srv/big.bin"],
        "no temporary one"
    );
}

#[test]
fn in_place_a_cut_upload_starts_again_when_nothing_is_kept() {
    for (name, keep, forget) in [
        ("in-place-none", false, false),
        ("in-place-gone", true, true),
    ] {
        let (s, outcome) = in_place_cut_send(name, keep, forget);
        assert!(outcome.failed.is_empty(), "{name}: {:?}", outcome.failed);
        assert_eq!(outcome.restarted, 1, "{name}: « repris depuis le début »");
        assert_eq!(s.server.file("/srv/big.bin").unwrap(), content());
    }
}

#[test]
fn in_place_what_a_cut_kept_of_another_source_is_not_gone_on_from() {
    let s = setup();
    s.server.set_in_place(true);
    s.server.set_resumes(true);
    let dir = scratch_dir("in-place-other");
    fs::write(dir.join("big.bin"), content()).unwrap();
    s.server.cut_at(100 * 1024);
    let work = transfer(
        Mode::Copy,
        dir.join("big.bin"),
        "big.bin",
        at("/srv"),
        OnConflict::Ask,
    );
    let mut cut_for_good = OpCtl::answering(|_| Vec::new());
    let _ = &mut cut_for_good;
    // (cut for good: no wait left; the upload stays kept for the source as it was)
    let mut s = s;
    s.ops.waits = Vec::new();
    let outcome = s.ops.run(&work, &ctl());
    assert_eq!(outcome.failed.len(), 1);
    // the source changes: what was kept is not its own
    let mut other = content();
    other[0] ^= 1;
    fs::write(dir.join("big.bin"), &other).unwrap();
    s.server.set_health(Health::Open);
    s.ops.waits = vec![Duration::ZERO; 3];
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/big.bin").unwrap(), other);
}

/// Receives `big.bin` from a server whose reads resume (S3), cut after 100 Kio; when
/// `changed`, the file is written again on the server while the connection is lost.
fn resumed_receive(name: &str, changed: bool) -> (Outcome, std::path::PathBuf, Vec<u8>) {
    let mut s = setup();
    s.server.set_reads_resume(true);
    s.server.put("/srv/big.bin", &content());
    let mut other = content();
    other[0] ^= 0xff;
    if changed {
        let (server, bytes) = (s.server.clone(), other.clone());
        s.ops.pause = Box::new(move |_| {
            server.put("/srv/big.bin", &bytes);
            server.set_health(Health::Open);
        });
    }
    let dir = scratch_dir(name);
    s.server.cut_at(100 * 1024);
    let work = transfer(
        Mode::Copy,
        at("/srv/big.bin"),
        "big.bin",
        dir.clone(),
        OnConflict::Ask,
    );
    let outcome = s.ops.run(&work, &ctl());
    let want = if changed { other } else { content() };
    (outcome, dir, want)
}

#[test]
fn a_cut_reception_goes_on_where_the_server_says_the_file_is_the_same() {
    let (outcome, dir, want) = resumed_receive("receive-resumed", false);
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(outcome.restarted, 0, "gone on, not started again");
    assert!(outcome.verified);
    assert_eq!(fs::read(dir.join("big.bin")).unwrap(), want);
}

#[test]
fn a_cut_reception_of_a_file_changed_meanwhile_starts_again() {
    let (outcome, dir, want) = resumed_receive("receive-changed", true);
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(outcome.restarted, 1, "never two versions in one file");
    assert!(outcome.verified);
    assert_eq!(fs::read(dir.join("big.bin")).unwrap(), want);
}

/// A setup whose disk says every source has extra data (NTFS streams), as Windows would.
fn with_streams() -> Setup {
    let mut s = setup();
    s.ops.streams = Box::new(|sources, _| Some(sources.to_vec()));
    s
}

/// `a.txt` (`mine`) of a new folder of the disk, to go to `/srv` by `mode`.
fn a_with_streams(name: &str, mode: Mode) -> (PathBuf, Work) {
    let dir = scratch_dir(name);
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        mode,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Ask,
    );
    (dir.join("a.txt"), work)
}

#[test]
fn a_move_to_a_server_asks_first_when_the_files_have_extra_data() {
    let s = with_streams();
    let (_, work) = a_with_streams("streams-move", Mode::Move);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let outcome = s.ops.run(&work, &OpCtl::answering_streams(asked.clone()));
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(
        *asked.lock().unwrap(),
        [(1, "<sftp c1>".to_string())],
        "asked once"
    );
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"mine", "then moved");
}

#[test]
fn an_agents_move_to_a_server_of_files_with_extra_data_is_not_done() {
    let s = with_streams();
    let (from, work) = a_with_streams("streams-agent", Mode::Move);
    let outcome = s.ops.run(&work, &OpCtl::answering_as(true, |_| Vec::new()));
    assert_eq!(
        outcome.fatal.as_deref(),
        Some(messages::streams_kept_from_agent(1, "<sftp c1>").as_str())
    );
    assert!(from.exists(), "the source is kept");
    assert!(s.server.file("/srv/a.txt").is_none(), "nothing sent");
}

#[test]
fn a_copy_to_a_server_says_the_extra_data_it_left_behind() {
    let s = with_streams();
    let (from, work) = a_with_streams("streams-copy", Mode::Copy);
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(
        outcome.no_streams.as_deref(),
        Some(messages::streams_not_copied(1, "<sftp c1>").as_str())
    );
    assert!(from.exists());
}

#[test]
fn files_without_extra_data_go_to_a_server_without_a_word() {
    let s = setup();
    let (_, work) = a_with_streams("streams-none", Mode::Move);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let outcome = s.ops.run(&work, &OpCtl::answering_streams(asked.clone()));
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(outcome.no_streams, None);
}

/// The limits the conflict questions of a copy of `a.txt` to `dest` carry.
fn limits_asked(s: &Setup, dest: PathBuf, name: &str) -> Vec<Option<ReplaceLimit>> {
    limits_asked_by(s, dest, name, OnConflict::Ask)
}

/// The limits of the questions a copy of `a.txt` to `dest` asks under `rule`, each answered
/// « Ignorer ».
fn limits_asked_by(
    s: &Setup,
    dest: PathBuf,
    name: &str,
    rule: OnConflict,
) -> Vec<Option<ReplaceLimit>> {
    let dir = scratch_dir(name);
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(Mode::Copy, dir.join("a.txt"), "a.txt", dest, rule);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let ctl = OpCtl::answering(move |list| {
        seen.lock().unwrap().extend(list.iter().map(|c| c.limit));
        list.iter()
            .map(|c| (hold_core::path::join(&c.folder, &c.name), Resolve::Skip))
            .collect()
    });
    let outcome = s.ops.run(&work, &ctl);
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    asked.lock().unwrap().clone()
}

#[test]
fn replacing_on_a_server_that_overwrites_carries_its_limit() {
    let s = setup();
    s.server.put("/srv/a.txt", b"there");
    // a server whose rename refuses a name taken: « Remplacer » promises
    assert_eq!(limits_asked(&s, at("/srv"), "safe"), [None]);
    // SFTP that overwrites
    s.server.set_overwrites(true);
    let sftp = ReplaceLimit {
        kind: LimitKind::Overwrites,
        connection: ConnectionId::Saved(1),
        send_back: false,
    };
    assert_eq!(limits_asked(&s, at("/srv"), "sftp"), [Some(sftp)]);
    // FTP that overwrites: the same, for its own connection
    let ftp = Connection::new(ConnectionId::Saved(2), "ovh-perso", RemoteKind::Ftp);
    s.ops
        .dirs()
        .open(&Access::direct(&ftp, None, None), 1, &mut |_| {})
        .unwrap();
    let ftp_at = RemoteLocation {
        kind: RemoteKind::Ftp,
        connection: ConnectionId::Saved(2),
        path: "/srv".into(),
    }
    .to_path()
    .unwrap();
    assert_eq!(
        limits_asked(&s, ftp_at, "ftp"),
        [Some(ReplaceLimit {
            connection: ConnectionId::Saved(2),
            ..sftp
        })]
    );
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"there");
}

/// A person's « Remplacer » chosen beforehand on a server that overwrites is confirmed by
/// « Remplacer sur … » (`replace_on_a_server_that_overwrites_is_confirmed_first`), no longer by
/// the conflict window.
#[test]
fn replace_chosen_beforehand_on_a_server_that_overwrites_is_asked_with_its_limit() {
    let s = setup();
    s.server.put("/srv/a.txt", b"there");
    s.server.set_overwrites(true);
    let asked = limits_asked_by(&s, at("/srv"), "replace-overwrites", OnConflict::Replace);
    assert!(asked.is_empty(), "no conflict window: {asked:?}");
    // (the test handle confirms « Remplacer »)
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"mine");
    s.server.put("/srv/a.txt", b"there");
    // « Garder les deux » chosen beforehand stays without a question
    let kept = limits_asked_by(&s, at("/srv"), "keep-overwrites", OnConflict::KeepBoth);
    assert!(kept.is_empty());
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"there");
}

#[test]
fn replace_chosen_beforehand_on_a_safe_server_asks_nothing() {
    let s = setup();
    s.server.put("/srv/a.txt", b"there");
    let asked = limits_asked_by(&s, at("/srv"), "replace-safe", OnConflict::Replace);
    assert!(asked.is_empty());
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"mine");
}

/// A2: a server's folder that cannot be listed says why in the copies' words, never by the
/// error's own name.
#[test]
fn a_folder_a_server_will_not_list_says_why_in_words() {
    use hold_core::listing::ListError;
    assert_eq!(
        super::listed(ListError::AccessDenied).message(),
        "Accès refusé."
    );
    assert_eq!(
        super::listed(ListError::NotFound).message(),
        "introuvable sur le serveur"
    );
    assert_eq!(
        super::listed(ListError::ServerSilent).message(),
        "connexion perdue"
    );
    assert_eq!(super::listed(ListError::Os(5)), RemoteError::Lost);
}

/// Copies `a.txt` (`mine`) onto `/srv/a.txt` (`there`) on a server whose rename overwrites,
/// « Remplacer » chosen beforehand, « Remplacer sur … » answered `confirm`; what it says and
/// what was asked.
fn replace_on_overwriting(name: &str, confirm: Option<bool>) -> (Setup, Outcome, Vec<ReplaceAsk>) {
    let s = setup();
    s.server.set_overwrites(true);
    s.server.put("/srv/a.txt", b"there");
    let dir = scratch_dir(name);
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Replace,
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let ctl = OpCtl::answering_confirm(|_| Vec::new(), confirm, asked.clone());
    let outcome = s.ops.run(&work, &ctl);
    let asked = asked.lock().unwrap().clone();
    (s, outcome, asked)
}

/// Spec l.311: on a server whose rename overwrites, « Remplacer » is confirmed once, naming the
/// file, before anything is written; « Remplacer » then replaces it.
#[test]
fn replace_on_a_server_that_overwrites_is_confirmed_first() {
    let (s, outcome, asked) = replace_on_overwriting("confirm-replace", Some(false));
    assert_eq!(asked.len(), 1, "asked once");
    assert_eq!(asked[0].kind, LimitKind::Overwrites);
    assert_eq!(asked[0].connection, ConnectionId::Saved(1));
    assert_eq!(asked[0].files.len(), 1);
    assert_eq!(asked[0].files[0].0, "a.txt");
    assert_eq!(asked[0].files[0].1, 5, "the size of the file there");
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"mine");
}

/// « Annuler » (the default) cancels the copy: nothing is written.
#[test]
fn replace_cancelled_at_its_confirmation_writes_nothing() {
    let (s, outcome, asked) = replace_on_overwriting("confirm-cancel", None);
    assert_eq!(asked.len(), 1);
    assert!(outcome.cancelled);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"there");
    assert!(s.server.file("/srv/a (2).txt").is_none());
}

/// « Garder les deux » at the confirmation: the new one takes the free name, the old one stays.
#[test]
fn keep_both_at_the_confirmation_keeps_the_old_file() {
    let (s, outcome, _) = replace_on_overwriting("confirm-keep", Some(true));
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"there");
    assert_eq!(s.server.file("/srv/a (2).txt").unwrap(), b"mine");
}

/// A server that refuses to overwrite promises « Remplacer »: nothing is asked.
#[test]
fn replace_on_a_server_that_refuses_to_overwrite_asks_nothing() {
    let s = setup();
    s.server.put("/srv/a.txt", b"there");
    let dir = scratch_dir("confirm-none");
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Replace,
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let outcome = s.ops.run(
        &work,
        &OpCtl::answering_confirm(|_| Vec::new(), None, asked.clone()),
    );
    assert!(asked.lock().unwrap().is_empty());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"mine");
}

/// Spec l.314: S3 without conditions nor versions asks it too, as `noConditions`.
#[test]
fn replace_in_place_without_conditions_nor_versions_is_confirmed_first() {
    let s = in_place(crate::remote::Conditions::default());
    let dir = scratch_dir("confirm-s3");
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Replace,
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let outcome = s.ops.run(
        &work,
        &OpCtl::answering_confirm(|_| Vec::new(), None, asked.clone()),
    );
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].kind, LimitKind::NoConditions);
    assert!(outcome.cancelled);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"there");
}

/// « Remplacer sur … » answered « Remplacer »: the object is written over, without condition,
/// and the copy says nothing failed (spec l.314).
#[test]
fn replace_in_place_without_conditions_nor_versions_confirmed_writes_over() {
    let s = in_place(crate::remote::Conditions::default());
    let dir = scratch_dir("confirm-s3-yes");
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Replace,
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let outcome = s.ops.run(
        &work,
        &OpCtl::answering_confirm(|_| Vec::new(), Some(false), asked.clone()),
    );
    assert_eq!(asked.lock().unwrap().len(), 1, "asked once");
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert!(!outcome.cancelled);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"mine");
    assert!(outcome.kept_old.is_empty(), "nothing put aside on S3");
}

/// An agent's copy asks no « Remplacer sur … »: on a server that overwrites, its « Remplacer »
/// chosen beforehand shows the conflict, with its limit, and is never silent (review M1).
#[test]
fn an_agents_replace_on_a_server_that_overwrites_shows_the_conflict() {
    let s = setup();
    s.server.set_overwrites(true);
    s.server.put("/srv/a.txt", b"there");
    let dir = scratch_dir("confirm-agent");
    fs::write(dir.join("a.txt"), b"mine").unwrap();
    let work = transfer(
        Mode::Copy,
        dir.join("a.txt"),
        "a.txt",
        at("/srv"),
        OnConflict::Replace,
    );
    let shown = Arc::new(Mutex::new(Vec::new()));
    let noted = shown.clone();
    let ctl = OpCtl::answering_as(true, move |list| {
        noted
            .lock()
            .unwrap()
            .extend(list.iter().map(|c| c.limit.is_some()));
        list.iter()
            .map(|c| (hold_core::path::join(&c.folder, &c.name), Resolve::Skip))
            .collect()
    });
    let outcome = s.ops.run(&work, &ctl);
    assert_eq!(
        *shown.lock().unwrap(),
        [true],
        "the conflict, with its limit"
    );
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/srv/a.txt").unwrap(), b"there");
}

/// Files of a flat view (Ctrl B) sent to a server: with « Garder les sous-dossiers », each in
/// its own subfolder, made there, and one Ctrl Z takes them all back; without it, all in one
/// folder, the second of a name asked about.
#[test]
fn the_files_of_a_flat_view_go_to_their_folders_on_a_server() {
    use hold_core::ops::FromFlat;
    let s = setup();
    let root = scratch_dir("flat");
    let mut sources = Vec::new();
    for dir in ["a", "c"] {
        fs::create_dir_all(root.join(dir)).unwrap();
        let path = root.join(dir).join("x.txt");
        fs::write(&path, dir).unwrap();
        sources.push(Source {
            path,
            name: "x.txt".into(),
            is_dir: false,
        });
    }
    // (the disk's paths are Windows' for the subfolders: told by `FromFlat` in hold-core; here,
    // a server's folder gives each its own)
    let work = |keep| Work::Transfer {
        mode: Mode::Copy,
        sources: sources.clone(),
        dest: at("/srv/neuf"),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: Some(FromFlat {
            root: root.clone(),
            keep,
        }),
    };
    // unchecked: one question, for the second
    let asked = Arc::new(Mutex::new(Vec::new()));
    let told = asked.clone();
    let ctl = OpCtl::answering(move |list| {
        told.lock().unwrap().push(list.len());
        list.iter()
            .map(|c| (hold_core::path::join(&c.folder, &c.name), Resolve::KeepBoth))
            .collect()
    });
    let out = s.ops.run(&work(false), &ctl);
    assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
    assert_eq!(*asked.lock().unwrap(), [1]);
    assert_eq!(s.server.file("/srv/neuf/x.txt").unwrap(), b"a");
    assert_eq!(s.server.file("/srv/neuf/x (2).txt").unwrap(), b"c");
    // Ctrl Z: the files, then the folder it made
    let steps = hold_core::ops::undo::inverse(&out.done, &out.seen);
    let undo = s
        .ops
        .run(&Work::Steps(steps), &OpCtl::answering(|_| Vec::new()));
    assert!(undo.failed.is_empty() && undo.changed == 0, "{undo:?}");
    assert!(
        !s.server.paths().iter().any(|p| p.starts_with("/srv/neuf")),
        "{:?}",
        s.server.paths()
    );
}

/// The folders between the destination and a file's own are made one by one, and told.
#[test]
fn the_folders_missing_are_told_from_the_highest() {
    let s = setup();
    let made = folders_made(&s.ops, &at("/srv"), &at("/srv/2025/Énergie")).unwrap();
    let paths: Vec<PathBuf> = made.into_iter().map(|(p, _)| p).collect();
    assert_eq!(paths, [at("/srv/2025"), at("/srv/2025/Énergie")]);
    assert!(
        folders_made(&s.ops, &at("/srv"), &at("/srv/2025/Énergie"))
            .unwrap()
            .is_empty()
    );
}

/// Names taken in several folders of a server: one question for them all, not one a folder.
#[test]
fn a_flat_view_asks_once_for_all_its_folders() {
    use hold_core::ops::FromFlat;
    let s = setup();
    let root = scratch_dir("flat-once");
    let sources: Vec<Source> = ["un.txt", "deux.txt"]
        .into_iter()
        .map(|name| {
            let path = root.join(name);
            fs::write(&path, name).unwrap();
            Source {
                path,
                name: name.into(),
                is_dir: false,
            }
        })
        .collect();
    let twice = [sources.clone(), sources].concat();
    let work = |sources: &[Source]| Work::Transfer {
        mode: Mode::Copy,
        sources: sources.to_vec(),
        dest: at("/srv/neuf"),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: Some(FromFlat {
            root: root.clone(),
            keep: false,
        }),
    };
    let none = OpCtl::answering(|_| Vec::new());
    assert!(s.ops.run(&work(&twice[..2]), &none).failed.is_empty());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let told = asked.clone();
    let ctl = OpCtl::answering(move |list| {
        told.lock().unwrap().push(list.len());
        list.iter()
            .map(|c| (hold_core::path::join(&c.folder, &c.name), Resolve::KeepBoth))
            .collect()
    });
    let out = s.ops.run(&work(&twice), &ctl);
    assert!(out.failed.is_empty() && out.fatal.is_none(), "{out:?}");
    // both at first; then each second of a name, in its turn
    assert_eq!(*asked.lock().unwrap(), [2, 2]);
    // cancelled at the question: nothing written
    let before = s.server.paths().len();
    let flag: Arc<std::sync::OnceLock<Arc<std::sync::atomic::AtomicBool>>> = Arc::default();
    let set = flag.clone();
    let ctl = OpCtl::answering(move |_| {
        let cancel = set.get().unwrap();
        cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        Vec::new()
    });
    flag.set(ctl.cancel_flag()).unwrap();
    let out = s.ops.run(&work(&twice), &ctl);
    assert!(out.cancelled, "{out:?}");
    assert_eq!(s.server.paths().len(), before);
}
