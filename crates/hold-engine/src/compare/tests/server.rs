//! Comparing with a server: the folders of [`MemoryRemote`], through their sessions.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use hold_core::compare::{Line, Options, Side, Sign};
use hold_core::remote::{Connection, ConnectionId, Dates, Health, RemoteKind, RemoteLocation};
use hold_core::state::{CompareEnd, CompareJob, CompareLost, RemoteContents, ToDownload};

use super::{Disk, TempTree, dir, file, job, signs};
use crate::compare::{Event, Servers, run_with};
use crate::remote::{Access, MemoryRemote, RemoteDirs};

/// Two connections to one [`MemoryRemote`], open.
struct Server {
    remote: Arc<MemoryRemote>,
    dirs: RemoteDirs,
    scratch: PathBuf,
}

/// A date of the files of the disk ([`Disk`]).
const WHEN: i64 = 1_000_000;

impl Server {
    fn new(name: &str) -> Self {
        let remote = Arc::new(MemoryRemote::new(&[]));
        let dirs = RemoteDirs::new(Arc::new(Disk), remote.clone());
        for (id, name) in [(1, "vps-prod"), (2, "sauvegardes")] {
            let c = Connection::new(ConnectionId::Saved(id), name, RemoteKind::Sftp);
            dirs.open(&Access::direct(&c, None, None), 1, &mut |_| {})
                .unwrap();
        }
        let scratch = std::env::temp_dir().join(format!(
            "hold-engine-compare-scratch-{}-{name}",
            std::process::id()
        ));
        std::fs::create_dir_all(&scratch).unwrap();
        Self {
            remote,
            dirs,
            scratch,
        }
    }

    /// The folders under `root` holding `files`, each with its bytes and its date.
    fn tree(&self, root: &str, files: &[(&str, &str, i64)]) {
        let mut folders: BTreeMap<String, Vec<_>> = BTreeMap::new();
        folders.insert(root.to_string(), Vec::new());
        for (path, bytes, when) in files {
            let full = format!("{root}/{path}");
            self.remote.put(&full, bytes.as_bytes());
            let mut at = root.to_string();
            let mut names = path.split('/').peekable();
            while let Some(name) = names.next() {
                let entry = match names.peek() {
                    Some(_) => dir(name),
                    None => file(name, bytes.len() as u64, *when),
                };
                let listed = folders.entry(at.clone()).or_default();
                if !listed
                    .iter()
                    .any(|e: &hold_core::entry::Entry| e.name == entry.name)
                {
                    listed.push(entry);
                }
                at = format!("{at}/{name}");
            }
        }
        for (path, entries) in folders {
            self.remote.folder(&path, entries);
        }
    }

    /// The virtual path of `path` on the connection `id`.
    fn at(id: u32, path: &str) -> PathBuf {
        RemoteLocation {
            kind: RemoteKind::Sftp,
            connection: ConnectionId::Saved(id),
            path: path.into(),
        }
        .to_path()
        .unwrap()
    }

    /// Every event of the comparison of `job`, `on` called as each comes.
    fn run(&self, job: &CompareJob, on: &dyn Fn(&Event)) -> (Vec<Event>, Vec<Line>, CompareEnd) {
        let mut events = Vec::new();
        let (mut lines, mut end) = (Vec::new(), None);
        let servers = Servers {
            dirs: &self.dirs,
            scratch: &self.scratch,
        };
        let cancel = AtomicBool::new(false);
        // (a batch at each line: what `on` does happens in the middle of the walk)
        run_with(
            &self.dirs,
            Some(servers),
            job,
            &cancel,
            Duration::ZERO,
            1,
            &mut |event| {
                on(&event);
                match event {
                    Event::Found { lines: found, .. } => lines.extend(found),
                    Event::Done(e) => end = Some(e),
                    other => events.push(other),
                }
            },
        );
        (events, lines, end.expect("an end"))
    }

    fn scratch_is_empty(&self) -> bool {
        std::fs::read_dir(&self.scratch).unwrap().next().is_none()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

fn sorted(lines: &[Line]) -> Vec<(String, Sign)> {
    let mut got = signs(lines);
    got.sort_by(|a, b| a.0.cmp(&b.0));
    got
}

fn expected(lines: &[(&str, Sign)]) -> Vec<(String, Sign)> {
    lines.iter().map(|(n, s)| (n.to_string(), *s)).collect()
}

fn by_contents(remote_contents: RemoteContents, left: &Path, right: &Path) -> CompareJob {
    let options = Options {
        contents: true,
        ..Options::default()
    };
    CompareJob {
        remote_contents,
        ..job(left, right, options)
    }
}

#[test]
fn a_folder_of_the_disk_and_a_folder_of_a_server_are_compared_down_their_subfolders() {
    let t = TempTree::new("disque-serveur");
    std::fs::create_dir_all(t.0.join("g/sous")).unwrap();
    t.write("g/pareil.txt", b"abc");
    t.write("g/ici.txt", b"abc");
    t.write("g/sous/autre.txt", b"abcd");
    let server = Server::new("disque-serveur");
    server.tree(
        "/www",
        &[
            ("pareil.txt", "abc", WHEN),
            ("sous/autre.txt", "ab", WHEN),
            ("sous/serveur.txt", "a", WHEN),
        ],
    );
    let j = job(&t.0.join("g"), &Server::at(1, "/www"), Options::default());
    let (_, lines, end) = server.run(&j, &|_| {});
    assert_eq!(
        sorted(&lines),
        expected(&[
            ("ici.txt", Sign::Right),
            ("pareil.txt", Sign::Equal),
            ("sous\\autre.txt", Sign::Differs),
            ("sous\\serveur.txt", Sign::Left),
        ])
    );
    assert_eq!(end, CompareEnd::default());
}

#[test]
fn two_folders_of_two_connections_are_compared() {
    let server = Server::new("deux-serveurs");
    server.tree(
        "/a",
        &[("x/pareil.txt", "abc", WHEN), ("seul.txt", "a", WHEN)],
    );
    server.tree("/b", &[("x/pareil.txt", "abc", WHEN)]);
    let j = job(
        &Server::at(1, "/a"),
        &Server::at(2, "/b"),
        Options::default(),
    );
    let (_, lines, end) = server.run(&j, &|_| {});
    assert_eq!(
        sorted(&lines),
        expected(&[("seul.txt", Sign::Right), ("x\\pareil.txt", Sign::Equal)])
    );
    assert_eq!(end, CompareEnd::default());
}

#[test]
fn contents_on_a_server_are_counted_first_and_downloaded_only_once_asked_for() {
    let t = TempTree::new("contenu-serveur");
    std::fs::create_dir_all(t.0.join("g/sous")).unwrap();
    t.write("g/pareil.bin", b"abcdef");
    t.write("g/sous/change.bin", b"abcdef");
    let server = Server::new("contenu-serveur");
    server.tree(
        "/www",
        &[
            ("pareil.bin", "abcdef", WHEN),
            ("sous/change.bin", "abcxef", WHEN),
        ],
    );
    let (left, right) = (t.0.join("g"), Server::at(1, "/www"));

    let (_, lines, end) = server.run(&by_contents(RemoteContents::Ask, &left, &right), &|_| {});
    assert_eq!(server.remote.bytes_read(), 0, "nothing without a yes");
    assert!(lines.iter().all(|l| l.base == Sign::Equal));
    assert_eq!(
        end.to_download,
        Some(ToDownload {
            files: 2,
            bytes: 12
        })
    );

    let (events, lines, end) = server.run(
        &by_contents(RemoteContents::Download, &left, &right),
        &|_| {},
    );
    assert_eq!(
        sorted(&lines),
        expected(&[
            ("pareil.bin", Sign::Equal),
            ("sous\\change.bin", Sign::Differs),
        ])
    );
    assert_eq!(end, CompareEnd::default());
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Progress(p) if p.downloaded == 12
    )));
}

#[test]
fn contents_between_two_servers_leave_nothing_on_this_pc() {
    let server = Server::new("contenu-deux");
    server.tree(
        "/a",
        &[("pareil.bin", "abcdef", WHEN), ("c.bin", "abc", WHEN)],
    );
    server.tree(
        "/b",
        &[("pareil.bin", "abcdef", WHEN), ("c.bin", "abd", WHEN)],
    );
    let (a, b) = (Server::at(1, "/a"), Server::at(2, "/b"));
    let (_, _, end) = server.run(&by_contents(RemoteContents::Ask, &a, &b), &|_| {});
    // (both sides are downloaded)
    assert_eq!(
        end.to_download,
        Some(ToDownload {
            files: 4,
            bytes: 18
        })
    );
    let (_, lines, _) = server.run(&by_contents(RemoteContents::Download, &a, &b), &|_| {});
    assert_eq!(
        sorted(&lines),
        expected(&[("c.bin", Sign::Differs), ("pareil.bin", Sign::Equal)])
    );
    assert!(server.scratch_is_empty());
}

#[test]
fn a_server_lost_on_the_way_stops_the_comparison_and_its_unread_folder_says_nothing() {
    let t = TempTree::new("coupure");
    std::fs::create_dir_all(t.0.join("g/photos")).unwrap();
    t.write("g/a.txt", b"abc");
    t.write("g/photos/p.jpg", b"abc");
    let server = Server::new("coupure");
    server.tree(
        "/www",
        &[("a.txt", "abc", WHEN), ("photos/p.jpg", "abc", WHEN)],
    );
    let j = job(&t.0.join("g"), &Server::at(1, "/www"), Options::default());
    let (_, lines, end) = server.run(&j, &|event| {
        // (cut once the roots are compared)
        if matches!(event, Event::Found { lines, .. } if !lines.is_empty()) {
            server.remote.set_health(Health::Lost { tries: 0 });
        }
    });
    assert_eq!(sorted(&lines), expected(&[("a.txt", Sign::Equal)]));
    assert_eq!(
        end.lost,
        Some(CompareLost {
            side: Side::Right,
            folder: "photos".into(),
            more: false
        })
    );
    assert_eq!(end.unreadable_count, 0);
    assert!(!end.cancelled, "not stopped by the person");
}

#[test]
fn dates_to_the_minute_are_ignored_unless_the_person_chose() {
    let t = TempTree::new("minute");
    t.write("g/a.txt", b"abc");
    let server = Server::new("minute");
    server.tree("/www", &[("a.txt", "abc", WHEN + 40_000)]);
    server.remote.set_listed_dates(Dates::Minute);
    let j = job(&t.0.join("g"), &Server::at(1, "/www"), Options::default());

    let (events, lines, _) = server.run(&j, &|_| {});
    assert!(matches!(events[..], [Event::MinuteDates(Side::Right)]));
    assert_eq!(lines[0].base, Sign::Equal);

    // unchecked by the person: the dates count, as listed
    let j = CompareJob {
        date_chosen: true,
        ..j
    };
    let (events, lines, _) = server.run(&j, &|_| {});
    assert!(events.is_empty());
    assert_eq!(lines[0].base, Sign::Left);
}

#[test]
fn the_files_own_dates_are_read_for_the_names_both_sides_have() {
    let t = TempTree::new("dates");
    for name in ["g/pareil.txt", "g/sans.txt", "g/ici.txt"] {
        t.write(name, b"abc");
    }
    let server = Server::new("dates");
    // (listed with the date each was sent, long after the files' own)
    let sent = WHEN + 9_000_000;
    server.tree(
        "/www",
        &[
            ("pareil.txt", "abc", sent),
            ("sans.txt", "abc", sent),
            ("la-bas.txt", "abc", sent),
        ],
    );
    server.remote.set_listed_dates(Dates::Apart);
    server.remote.put_date("/www/pareil.txt", WHEN);
    let j = job(&t.0.join("g"), &Server::at(1, "/www"), Options::default());

    let (_, lines, end) = server.run(&j, &|_| {});
    // (a file with no date of its own is compared by its size alone)
    assert_eq!(
        sorted(&lines),
        expected(&[
            ("ici.txt", Sign::Right),
            ("la-bas.txt", Sign::Left),
            ("pareil.txt", Sign::Equal),
            ("sans.txt", Sign::Equal),
        ])
    );
    assert_eq!(end.undated, 1);
    assert_eq!(server.remote.dates_read(), 2, "one request a pair, no more");
}
