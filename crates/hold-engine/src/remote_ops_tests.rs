use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::ListError;
use hold_core::ops::queue::Lanes;
use hold_core::ops::{Done, Outcome, Source, Step, Work};
use hold_core::remote::{Connection, ConnectionId, RemoteKind, RemoteLocation};

use super::*;
use crate::lister::DirSource;
use crate::remote::MemoryRemote;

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
        dirs.open(&vps, None, None, &mut |_| {}).unwrap();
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
    // what would go to a recycle bin stays: a server has none
    let outcome = s.ops.run(
        &Work::Steps(vec![Step::Recycle(at("/var/www/index.html"), None)]),
        &ctl(),
    );
    assert_eq!(outcome.failed[0].name, "index.html");
    assert!(s.server.file("/var/www/index.html").is_some());
}
