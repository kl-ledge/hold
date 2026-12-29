use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::ListError;
use hold_core::ops::queue::Lanes;
use hold_core::ops::{Done, Outcome, Source, Step, Work};
use hold_core::remote::{Connection, ConnectionId, RemoteKind, RemoteLocation};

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

/// The disk: what it was asked to run.
#[derive(Default)]
struct Disk {
    ran: Mutex<Vec<Work>>,
}

impl OpSource for Disk {
    fn lanes(&self, _: &[PathBuf]) -> Lanes {
        Lanes {
            disks: vec![3],
            ..Lanes::default()
        }
    }
    fn run(&self, work: &Work, _: &OpCtl) -> Outcome {
        self.ran.lock().unwrap().push(work.clone());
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
    disk: Arc<Disk>,
}

fn setup(open: bool) -> Setup {
    let server = Arc::new(MemoryRemote::new(&[]));
    server.put_dir("/var");
    server.put_dir("/var/www");
    server.put("/var/www/index.html", b"<html>");
    server.folder(
        "/var/www/site",
        vec![Entry::new("a.txt", EntryKind::File, 1, 0, 0)],
    );
    server.put("/var/www/site/a.txt", b"a");
    let dirs = Arc::new(RemoteDirs::new(Arc::new(NoDirs), server.clone()));
    if open {
        let vps = Connection::new(ConnectionId::Saved(1), "vps-prod", RemoteKind::Sftp);
        dirs.open(&Access::direct(&vps, None, None), 1, &mut |_| {})
            .unwrap();
    }
    let disk = Arc::new(Disk::default());
    Setup {
        ops: RemoteOps::new(disk.clone(), dirs),
        server,
        disk,
    }
}

fn ctl() -> OpCtl {
    OpCtl::answering(|_| Vec::new())
}

#[test]
fn a_remote_path_takes_its_connection_s_lane_and_a_local_one_the_disk_s() {
    let s = setup(true);
    let lanes = s
        .ops
        .lanes(&[at("/var/www/index.html"), PathBuf::from(r"C:\site")]);
    assert_eq!(lanes.disks, vec![3]);
    assert_eq!(lanes.connections, vec![ConnectionId::Saved(1)]);
    let only = s.ops.lanes(&[at("/var/www")]);
    assert!(only.disks.is_empty());
}

#[test]
fn a_local_operation_goes_to_the_disk_untouched() {
    let s = setup(true);
    let work = Work::NewFolder {
        path: PathBuf::from(r"C:\nouveau"),
    };
    s.ops.run(&work, &ctl());
    assert_eq!(*s.disk.ran.lock().unwrap(), vec![work]);
}

#[test]
fn a_rename_on_the_server_never_takes_a_name_that_is_there() {
    let s = setup(true);
    s.server.put("/var/www/old.html", b"old");
    let taken = Work::Rename {
        from: at("/var/www/index.html"),
        to: at("/var/www/old.html"),
    };
    let outcome = s.ops.run(&taken, &ctl());
    assert!(outcome.done.is_empty());
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(s.server.file("/var/www/old.html").unwrap(), b"old");

    let free = Work::Rename {
        from: at("/var/www/index.html"),
        to: at("/var/www/accueil.html"),
    };
    let outcome = s.ops.run(&free, &ctl());
    assert!(matches!(outcome.done[..], [Done::Renamed { .. }]));
    assert_eq!(outcome.seen.len(), 1, "seen, for Ctrl Z");
    assert_eq!(s.server.file("/var/www/accueil.html").unwrap(), b"<html>");
    assert!(s.disk.ran.lock().unwrap().is_empty());
}

#[test]
fn a_rename_that_left_the_old_one_keeps_it_unless_only_its_case_changed() {
    let s = setup(true);
    s.server.rename_keeps_old();
    let work = Work::Rename {
        from: at("/var/www/index.html"),
        to: at("/var/www/accueil.html"),
    };
    let outcome = s.ops.run(&work, &ctl());
    assert!(matches!(outcome.done[..], [Done::Renamed { .. }]));
    assert_eq!(outcome.kept_sources, [at("/var/www/index.html")]);
    // (on a server that ignores the case, the old name finds the file renamed: not kept)
    let work = Work::Rename {
        from: at("/var/www/accueil.html"),
        to: at("/var/www/Accueil.html"),
    };
    let outcome = s.ops.run(&work, &ctl());
    assert!(
        outcome.kept_sources.is_empty(),
        "{:?}",
        outcome.kept_sources
    );
    // (an accented letter too: été, Été)
    s.server.put("/var/www/été.txt", b"e");
    let work = Work::Rename {
        from: at("/var/www/été.txt"),
        to: at("/var/www/Été.txt"),
    };
    let outcome = s.ops.run(&work, &ctl());
    assert!(
        outcome.kept_sources.is_empty(),
        "{:?}",
        outcome.kept_sources
    );
}

#[test]
fn shift_f5_on_the_server_copies_there_under_the_free_name_never_over_one_taken() {
    let s = setup(true);
    let file = Source::new(&at("/var/www"), "index.html", false);
    let folder = Source::new(&at("/var/www"), "site", true);
    // (several: each under its free name, as on the disk)
    let outcome = s.ops.run(
        &Work::Duplicate {
            sources: vec![file.clone(), folder],
            name: None,
        },
        &ctl(),
    );
    assert_eq!(outcome.failed.len(), 0, "{:?}", outcome.failed);
    assert_eq!(
        outcome.done,
        vec![
            Done::Copied {
                from: at("/var/www/index.html"),
                to: at("/var/www/index (2).html"),
                made: None,
            },
            Done::Copied {
                from: at("/var/www/site"),
                to: at("/var/www/site (2)"),
                made: None,
            },
        ]
    );
    assert_eq!(outcome.seen.len(), 2, "seen, for Ctrl Z");
    assert_eq!(s.server.file("/var/www/index (2).html").unwrap(), b"<html>");
    assert_eq!(s.server.file("/var/www/site (2)/a.txt").unwrap(), b"a");
    assert_eq!(s.server.file("/var/www/index.html").unwrap(), b"<html>");

    // (one, named in the window; a name taken is refused, never replaced)
    let named = |name: &str| Work::Duplicate {
        sources: vec![file.clone()],
        name: Some(name.into()),
    };
    let outcome = s.ops.run(&named("accueil.html"), &ctl());
    assert!(matches!(outcome.done[..], [Done::Copied { .. }]));
    assert_eq!(s.server.file("/var/www/accueil.html").unwrap(), b"<html>");
    s.server.put("/var/www/old.html", b"old");
    let outcome = s.ops.run(&named("old.html"), &ctl());
    assert!(outcome.done.is_empty());
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(s.server.file("/var/www/old.html").unwrap(), b"old");
    assert!(s.disk.ran.lock().unwrap().is_empty());
}

#[test]
fn a_new_folder_and_a_new_file_are_made_on_the_server() {
    let s = setup(true);
    let outcome = s.ops.run(
        &Work::NewFolder {
            path: at("/var/www/img"),
        },
        &ctl(),
    );
    assert!(matches!(outcome.done[..], [Done::Created { .. }]));
    let outcome = s.ops.run(
        &Work::NewFile {
            path: at("/var/www/img/vide.txt"),
        },
        &ctl(),
    );
    assert!(matches!(outcome.done[..], [Done::Created { .. }]));
    assert_eq!(s.server.file("/var/www/img/vide.txt").unwrap(), b"");
    // (never over what is there)
    let again = s.ops.run(
        &Work::NewFile {
            path: at("/var/www/index.html"),
        },
        &ctl(),
    );
    assert_eq!(again.failed.len(), 1);
    assert_eq!(s.server.file("/var/www/index.html").unwrap(), b"<html>");
}

#[test]
fn a_deletion_on_the_server_takes_a_folder_with_all_it_holds() {
    let s = setup(true);
    let work = Work::Delete {
        sources: vec![Source {
            path: at("/var/www/site"),
            name: "site".into(),
            is_dir: true,
        }],
        seen: Vec::new(),
    };
    let outcome = s.ops.run(&work, &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(
        s.server.paths(),
        vec!["/var", "/var/www", "/var/www/index.html"]
    );
}

/// What is already gone is a failure, as before, and also said as absent: the list of the old
/// files kept takes it as deleted (PR 8b3).
#[test]
fn a_deletion_on_the_server_says_what_was_already_gone() {
    let s = setup(true);
    let source = |path: &str, name: &str| Source {
        path: at(path),
        name: name.into(),
        is_dir: false,
    };
    let work = Work::Delete {
        sources: vec![
            source("/var/www/index.html", "index.html"),
            source("/var/www/.parti.hold-1-ancien", ".parti.hold-1-ancien"),
        ],
        seen: Vec::new(),
    };
    let outcome = s.ops.run(&work, &ctl());
    assert_eq!(outcome.absent, vec![at("/var/www/.parti.hold-1-ancien")]);
    assert_eq!(outcome.failed.len(), 1);
    assert_eq!(outcome.failed[0].name, ".parti.hold-1-ancien");
    assert!(s.server.file("/var/www/index.html").is_none());
}

#[test]
fn a_server_has_no_recycle_bin() {
    let s = setup(true);
    let remote = at("/var/www/index.html");
    assert_eq!(
        s.ops.bin_refused(&[remote.clone(), PathBuf::from(r"C:\a")]),
        vec![remote]
    );
}

#[test]
fn without_a_session_an_operation_says_the_connection_is_lost() {
    let s = setup(false);
    let outcome = s.ops.run(
        &Work::NewFolder {
            path: at("/var/www/img"),
        },
        &ctl(),
    );
    assert_eq!(outcome.fatal.as_deref(), Some("connexion perdue"));
    assert_eq!(s.ops.name_taken(&at("/var/www/index.html")), None);
}

#[test]
fn a_taken_name_on_the_server_is_the_exact_one() {
    let s = setup(true);
    assert_eq!(
        s.ops.name_taken(&at("/var/www/index.html")).as_deref(),
        Some("index.html")
    );
    assert_eq!(s.ops.name_taken(&at("/var/www/INDEX.html")), None);
    assert!(s.ops.look(&at("/var/www")).unwrap().is_dir);
}

#[test]
fn ctrl_z_of_a_rename_on_the_server_gives_the_old_name_back_unless_taken() {
    let s = setup(true);
    let renamed = s.ops.run(
        &Work::Rename {
            from: at("/var/www/index.html"),
            to: at("/var/www/accueil.html"),
        },
        &ctl(),
    );
    let seen = renamed.seen[0].1;
    let back = Work::Steps(vec![Step::Rename {
        from: at("/var/www/accueil.html"),
        to: at("/var/www/index.html"),
        seen: Some(seen),
    }]);
    // its old name taken meanwhile: nothing replaced, counted
    s.server.put("/var/www/index.html", b"autre");
    let outcome = s.ops.run(&back, &ctl());
    assert_eq!((outcome.changed, outcome.done.len()), (1, 0));
    assert_eq!(s.server.file("/var/www/index.html").unwrap(), b"autre");
    // free again: back
    s.ops.run(
        &Work::Rename {
            from: at("/var/www/index.html"),
            to: at("/var/www/autre.html"),
        },
        &ctl(),
    );
    let outcome = s.ops.run(&back, &ctl());
    assert!(matches!(outcome.done[..], [Done::Renamed { .. }]));
    assert_eq!(s.server.file("/var/www/index.html").unwrap(), b"<html>");
    // the item changed since: left as it is
    s.server.put("/var/www/index.html", b"<html> changed");
    let changed = Work::Steps(vec![Step::Rename {
        from: at("/var/www/index.html"),
        to: at("/var/www/accueil.html"),
        seen: Some(seen),
    }]);
    let outcome = s.ops.run(&changed, &ctl());
    assert_eq!((outcome.changed, outcome.done.len()), (1, 0));
    // what would go to a recycle bin with no trace of how it was left stays, counted: a
    // server has no bin, and an item is deleted for good only as it was left
    let outcome = s.ops.run(
        &Work::Steps(vec![Step::Recycle(at("/var/www/index.html"), None)]),
        &ctl(),
    );
    assert_eq!((outcome.changed, outcome.failed.len()), (1, 0));
    assert!(s.server.file("/var/www/index.html").is_some());
}

fn stamp_of(s: &Setup, path: &str) -> Option<Stamp> {
    s.ops
        .dirs()
        .session(ConnectionId::Saved(1))
        .unwrap()
        .stat(path)
        .unwrap()
}

#[test]
fn ctrl_z_on_a_server_deletes_only_what_is_as_it_was_left_a_folder_only_empty() {
    let s = setup(true);
    s.server.put("/var/www/new.txt", b"sent");
    s.server.put_dir("/var/www/made");
    s.server.put_dir("/var/www/full");
    s.server.put("/var/www/full/x", b"x");
    s.server.put("/var/www/changed.txt", b"v1");
    let sent = stamp_of(&s, "/var/www/new.txt");
    let made = stamp_of(&s, "/var/www/made");
    let full = stamp_of(&s, "/var/www/full");
    let changed = stamp_of(&s, "/var/www/changed.txt");
    s.server.put("/var/www/changed.txt", b"v2 longer");
    let steps = vec![
        Step::Recycle(at("/var/www/new.txt"), sent),
        Step::Recycle(at("/var/www/made"), made),
        Step::Recycle(at("/var/www/full"), full),
        Step::Recycle(at("/var/www/changed.txt"), changed),
        // (no trace of it: never deleted alone)
        Step::Recycle(at("/var/www/index.html"), None),
        // (a copy whose original is gone: maybe all that is left of it)
        Step::RecycleCopy {
            path: at("/var/www/site/a.txt"),
            seen: stamp_of(&s, "/var/www/site/a.txt"),
            original: at("/var/www/gone.txt"),
        },
    ];
    let outcome = s.ops.run(&Work::Steps(steps), &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(s.server.file("/var/www/new.txt"), None);
    assert!(!s.server.paths().contains(&"/var/www/made".to_string()));
    assert_eq!(s.server.file("/var/www/full/x").as_deref(), Some(&b"x"[..]));
    assert_eq!(
        s.server.file("/var/www/changed.txt").as_deref(),
        Some(&b"v2 longer"[..])
    );
    assert!(s.server.file("/var/www/index.html").is_some());
    assert!(s.server.file("/var/www/site/a.txt").is_some());
    assert_eq!(outcome.changed, 4);
}

#[test]
fn deleting_on_a_server_takes_a_link_itself_never_what_it_leads_to() {
    // (review-qa's C1: `current -> releases/42` was emptied through the link)
    let s = setup(true);
    s.server.put_dir("/srv");
    s.server.put_dir("/srv/app");
    s.server.put_dir("/srv/app/releases");
    s.server.put_dir("/srv/app/releases/42");
    s.server.put("/srv/app/releases/42/index.php", b"<?php");
    s.server
        .put_link("/srv/app/current", "/srv/app/releases/42");
    let folder = |n: &str| Entry::new(n, EntryKind::Dir, 0, 0, 0);
    s.server.folder("/srv/app", vec![folder("current")]);
    s.server.folder(
        "/srv/app/releases/42",
        vec![Entry::new("index.php", EntryKind::File, 5, 0, 0)],
    );
    let delete = |path: &str, name: &str| Work::Delete {
        sources: vec![Source {
            path: at(path),
            name: name.into(),
            is_dir: true,
        }],
        seen: Vec::new(),
    };
    // the link alone
    let outcome = s.ops.run(&delete("/srv/app/current", "current"), &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(
        s.server.file("/srv/app/releases/42/index.php").as_deref(),
        Some(&b"<?php"[..])
    );
    // a folder with a link in it: the target stays whole
    s.server
        .put_link("/srv/app/current", "/srv/app/releases/42");
    s.server.put_dir("/srv/other");
    s.server.folder("/srv/other", vec![folder("current")]);
    s.server
        .put_link("/srv/other/current", "/srv/app/releases/42");
    let outcome = s.ops.run(&delete("/srv/other", "other"), &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert!(!s.server.paths().contains(&"/srv/other".to_string()));
    assert_eq!(
        s.server.file("/srv/app/releases/42/index.php").as_deref(),
        Some(&b"<?php"[..])
    );
}

#[test]
fn ctrl_z_of_a_move_from_a_server_whose_source_stayed_bins_the_copy_on_the_disk() {
    // (review-qa's N2: the disk's copy went to the server's side, « non pris en charge »)
    let s = setup(true);
    let copy = PathBuf::from(r"D:\site\index.html");
    let undo = |original: &str| {
        Work::Steps(vec![
            Step::RecycleCopy {
                path: copy.clone(),
                seen: None,
                original: at(original),
            },
            Step::Recycle(PathBuf::from(r"D:\site\made.txt"), None),
        ])
    };
    let outcome = s.ops.run(&undo("/var/www/index.html"), &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(
        *s.disk.ran.lock().unwrap(),
        vec![
            Work::Steps(vec![Step::Recycle(copy.clone(), None)]),
            Work::Steps(vec![Step::Recycle(
                PathBuf::from(r"D:\site\made.txt"),
                None
            )]),
        ]
    );
    // the original gone from the server: the copy may be all that is left of it, and stays
    s.disk.ran.lock().unwrap().clear();
    let outcome = s.ops.run(&undo("/var/www/gone.html"), &ctl());
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    assert_eq!(outcome.changed, 1);
    assert_eq!(
        *s.disk.ran.lock().unwrap(),
        vec![Work::Steps(vec![Step::Recycle(
            PathBuf::from(r"D:\site\made.txt"),
            None
        )])]
    );
}

/// A temporary folder of its own for the copies received, emptied.
fn temp(name: &str) -> (Arc<TempDir>, PathBuf) {
    let root = std::env::temp_dir().join(format!("hold-receive-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    (TempDir::new(root.clone(), std::process::id(), 1), root)
}

/// Where Enter receives, marking nothing, with `free` bytes free (unknown: `None`).
fn received(dir: &Arc<TempDir>, free: Option<u64>) -> Received {
    Received {
        temp: dir.clone(),
        mark: Box::new(|_| Ok(())),
        free: Box::new(move |_| free),
    }
}

fn receive(file: &str) -> Work {
    Work::Receive {
        file: at(file),
        size: 6,
    }
}

#[test]
fn enter_on_a_file_of_a_server_receives_a_marked_read_only_copy_that_stays_until_hold_closes() {
    let s = setup(true);
    let (dir, root) = temp("copy");
    let marked = Arc::new(Mutex::new(Vec::new()));
    let seen = marked.clone();
    let mark: Mark = Box::new(move |p: &Path| {
        seen.lock().unwrap().push(p.to_path_buf());
        Ok(())
    });
    let ops = s.ops.with_received(Received {
        temp: dir.clone(),
        mark,
        free: Box::new(|_| None),
    });
    let outcome = ops.run(&receive("/var/www/index.html"), &ctl());
    let copy = outcome.copy.expect("a copy to open");
    assert!(copy.starts_with(dir.path()));
    assert_eq!(copy.file_name().unwrap(), "index.html");
    assert_eq!(std::fs::read(&copy).unwrap(), b"<html>");
    assert!(std::fs::metadata(&copy).unwrap().permissions().readonly());
    assert_eq!(*marked.lock().unwrap(), vec![copy.clone()]);
    // (nothing of the person's touched: no disk work, nothing on the server)
    assert!(s.disk.ran.lock().unwrap().is_empty());
    dir.clear();
    assert!(!copy.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_reception_that_fails_or_is_stopped_leaves_no_copy() {
    let s = setup(true);
    let (dir, root) = temp("fails");
    let mut ops = s.ops.with_received(received(&dir, None));
    ops.waits = Vec::new(); // (no try left: a cut stays)
    let gone = ops.run(&receive("/var/www/gone.html"), &ctl());
    assert_eq!(gone.copy, None);
    assert_eq!(gone.failed.len(), 1);
    assert_eq!(gone.failed[0].name, "gone.html");
    let stopped = ctl();
    stopped
        .cancel_flag()
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let stopped = ops.run(&receive("/var/www/index.html"), &stopped);
    assert!(stopped.cancelled);
    assert_eq!(stopped.copy, None);
    // (cut last: the connection stays lost after it)
    s.server.cut_at(2);
    let cut = ops.run(&receive("/var/www/index.html"), &ctl());
    assert_eq!(cut.copy, None);
    assert_eq!(cut.failed[0].message, "connexion perdue");
    // (each failed folder went with what it held)
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .map(|d| d.flatten().collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_name_of_a_server_becomes_one_windows_takes() {
    assert_eq!(local_name("index.html"), "index.html");
    assert_eq!(local_name("a:b*c?.txt"), "a_b_c_.txt");
    assert_eq!(local_name("notes. "), "notes");
    assert_eq!(local_name("..."), "_");
    assert_eq!(local_name(".bashrc"), ".bashrc");
    // (Windows' devices, whatever their extension)
    assert_eq!(local_name("CON"), "_CON");
    assert_eq!(local_name("nul.txt"), "_nul.txt");
    assert_eq!(local_name("Aux.tar.gz"), "_Aux.tar.gz");
    assert_eq!(local_name("console.log"), "console.log");
    // (a long one cut in its stem, its extension kept)
    let long = local_name(&format!("{}.conf", "a".repeat(240)));
    assert_eq!(long.chars().count(), MAX_LOCAL_NAME);
    assert!(long.ends_with("a.conf"), "{long}");
}

#[test]
fn a_reception_tells_its_progress_tries_again_after_a_cut_and_asks_for_room_first() {
    let s = setup(true);
    let (dir, root) = temp("progress");
    let film = vec![7u8; 300_000];
    s.server.put("/var/www/film.mkv", &film);
    // (no room said free: « Pas assez de place » is asked, answered « Continuer quand même »)
    let looked = Arc::new(Mutex::new(0));
    let count = looked.clone();
    let mut ops = s.ops.with_received(Received {
        temp: dir.clone(),
        mark: Box::new(|_| Ok(())),
        free: Box::new(move |_| {
            *count.lock().unwrap() += 1;
            Some(10)
        }),
    });
    let mending = s.server.clone();
    ops.pause = Box::new(move |_| mending.set_health(hold_core::remote::Health::Open));
    ops.waits = vec![Duration::ZERO; 3];
    s.server.cut_at(100_000);
    let ctl = ctl();
    let outcome = ops.run(&receive("/var/www/film.mkv"), &ctl);
    let copy = outcome.copy.expect("received after the cut");
    assert_eq!(std::fs::read(&copy).unwrap(), film);
    let told = ctl.last_progress().expect("its progress told");
    assert_eq!(told.total_bytes, film.len() as u64);
    assert_eq!(told.bytes, film.len() as u64);
    assert_eq!(
        *looked.lock().unwrap(),
        1,
        "the room looked at before receiving"
    );
    dir.clear();
    let _ = std::fs::remove_dir_all(&root);
}

/// Recette 5.14 (spec l.371): F8 on a folder a part of which cannot be read deletes nothing,
/// not even what comes before that part, and says why in the spec's words.
#[test]
fn a_folder_a_part_of_which_cannot_be_read_is_not_deleted_at_all() {
    let s = setup(true);
    s.server.folder(
        "/var/www/site",
        vec![
            Entry::new("a.txt", EntryKind::File, 1, 0, 0),
            Entry::new("z", EntryKind::Dir, 0, 0, 0),
        ],
    );
    s.server.folder(
        "/var/www/site/z",
        vec![Entry::new("b.txt", EntryKind::File, 1, 0, 0)],
    );
    s.server.put("/var/www/site/z/b.txt", b"b");
    s.server.refuse_listing("/var/www/site/z");
    let work = Work::Delete {
        sources: vec![Source {
            path: at("/var/www/site"),
            name: "site".into(),
            is_dir: true,
        }],
        seen: Vec::new(),
    };
    let outcome = s.ops.run(&work, &ctl());
    assert_eq!(outcome.failed.len(), 1, "{:?}", outcome.failed);
    assert_eq!(outcome.failed[0].name, "", "a whole sentence");
    assert_eq!(
        outcome.failed[0].message,
        "Une partie de site/ ne peut pas être lue : rien n'est supprimé."
    );
    assert_eq!(
        s.server.file("/var/www/site/a.txt").unwrap(),
        b"a",
        "a.txt kept"
    );
    assert_eq!(s.server.file("/var/www/site/z/b.txt").unwrap(), b"b");
}

/// m1 of the review (spec l.371, « refusée avant d'avoir rien supprimé »): with two items, a
/// part of the second that cannot be read refuses the whole operation; the first, whole and
/// readable, is not deleted either.
#[test]
fn a_part_of_one_item_that_cannot_be_read_refuses_the_whole_deletion() {
    let s = setup(true);
    s.server.folder(
        "/var/www/docs",
        vec![Entry::new("secret", EntryKind::Dir, 0, 0, 0)],
    );
    s.server.put("/var/www/docs/secret/c.txt", b"c");
    s.server.refuse_listing("/var/www/docs/secret");
    let source = |path: &str, name: &str| Source {
        path: at(path),
        name: name.into(),
        is_dir: true,
    };
    let work = Work::Delete {
        sources: vec![
            source("/var/www/site", "site"),
            source("/var/www/docs", "docs"),
        ],
        seen: Vec::new(),
    };
    let outcome = s.ops.run(&work, &ctl());
    assert_eq!(outcome.failed.len(), 1, "{:?}", outcome.failed);
    assert_eq!(
        outcome.failed[0].message,
        "Une partie de docs/ ne peut pas être lue : rien n'est supprimé."
    );
    assert_eq!(
        s.server.file("/var/www/site/a.txt").unwrap(),
        b"a",
        "site kept"
    );
    assert_eq!(s.server.file("/var/www/docs/secret/c.txt").unwrap(), b"c");
}
