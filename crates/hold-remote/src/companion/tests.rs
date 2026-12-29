//! The companion's wire end to end, without a process: [`serve`] runs in a thread on a
//! [`MemoryRemote`], over two OS pipes, as hold-s3.exe would on its stdin and stdout.

use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hold_core::entry::{Entry, EntryKind};
use hold_core::remote::{
    Bastion, Components, Connection, ConnectionId, Dates, Health, Hop, Refusal, RemoteKind, Secret,
};
use hold_engine::remote::{
    Access, Conditions, HopAccess, MemoryRemote, RemoteError, RemoteSource, Session,
};

use super::{Beside, Companion, S3_PROGRAM, serve};

fn s3() -> Connection {
    Connection::new(ConnectionId::Typed(3), "aws-perso", RemoteKind::S3)
}

/// A companion whose program is `remote` served in a thread.
fn companion(remote: &Arc<MemoryRemote>) -> Companion {
    let remote = remote.clone();
    Companion::started_by(move || {
        let (from_hold, to_program) = io::pipe()?;
        let (from_program, to_hold) = io::pipe()?;
        let source: Arc<dyn RemoteSource> = remote.clone();
        std::thread::spawn(move || serve(source, from_hold, to_hold));
        Ok((Box::new(from_program), Box::new(to_program), None))
    })
}

fn open(c: &Companion) -> Arc<dyn Session> {
    c.connect(
        &Access::direct(&s3(), Some(&Secret::new("k")), None),
        &mut |_| {},
    )
    .unwrap()
}

#[test]
fn a_session_opens_through_the_program_telling_its_steps() {
    let remote = Arc::new(MemoryRemote::new(&["Connexion", "Lecture du dossier"]));
    let c = companion(&remote);
    let mut steps = Vec::new();
    let s = c
        .connect(
            &Access::direct(&s3(), Some(&Secret::new("clé")), Some("AB:CD")),
            &mut |s| {
                steps.push(s.to_string());
            },
        )
        .unwrap();
    assert_eq!(steps, ["Connexion", "Lecture du dossier"]);
    assert_eq!(remote.given(), [Some("clé".to_string())]);
    assert_eq!(remote.trusted(), ["AB:CD"]);
    assert_eq!(s.health(), Health::Open);
    remote.set_health(Health::Slow);
    assert_eq!(s.health(), Health::Slow);
}

#[test]
fn a_refusal_comes_back_whole() {
    let remote = Arc::new(MemoryRemote::default());
    remote.refuse(Some(Refusal::Refused {
        why: "Access Denied".into(),
    }));
    let c = companion(&remote);
    let refused = c
        .connect(&Access::direct(&s3(), None, None), &mut |_| {})
        .err();
    assert_eq!(
        refused,
        Some(Refusal::Refused {
            why: "Access Denied".into()
        })
    );
}

#[test]
fn a_listing_comes_in_its_batches() {
    let remote = Arc::new(MemoryRemote::default());
    let entries: Vec<Entry> = (0..2500)
        .map(|i| Entry::new(&format!("p{i:04}.jpg"), EntryKind::File, i, 7, 0))
        .collect();
    remote.folder("/photos", entries.clone());
    let s = open(&companion(&remote));
    let mut got = Vec::new();
    let n = s
        .list("/photos", 1000, &|| false, &mut |b| got.extend(b))
        .unwrap();
    assert_eq!((n, got), (2500, entries));
    let direct = (remote
        .connect(&Access::direct(&s3(), None, None), &mut |_| {})
        .unwrap())
    .list("/nothing", 1000, &|| false, &mut |_| {});
    assert_eq!(s.list("/nothing", 1000, &|| false, &mut |_| {}), direct);
}

#[test]
fn a_file_goes_up_and_comes_back_in_pieces() {
    let remote = Arc::new(MemoryRemote::default());
    remote.put_dir("/b");
    let s = open(&companion(&remote));
    // (more than the window of pieces, and not a whole number of them)
    let big: Vec<u8> = (0..(3 * 1024 * 1024 + 17))
        .map(|i| (i % 251) as u8)
        .collect();
    let sent = s
        .write("/b/big.bin", 0, &mut big.as_slice(), &|| false)
        .unwrap();
    assert_eq!(sent, big.len() as u64);
    assert_eq!(remote.file("/b/big.bin").as_deref(), Some(big.as_slice()));
    let mut back = Vec::new();
    let read = s.read("/b/big.bin", 0, &mut back, &|| false).unwrap();
    assert_eq!((read, back == big), (big.len() as u64, true));
    let mut tail = Vec::new();
    s.read("/b/big.bin", 1000, &mut tail, &|| false).unwrap();
    assert_eq!(tail, big[1000..]);
    assert_eq!(
        s.write("/b/big.bin", 0, &mut &b"x"[..], &|| false),
        Err(RemoteError::Exists),
        "never over what is there"
    );
}

/// A disk that refuses after its first bytes.
struct Full(usize);

impl Write for Full {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.0 == 0 {
            return Err(io::Error::other("disque plein"));
        }
        let n = buf.len().min(self.0);
        self.0 -= n;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A file that cannot be read past its first bytes.
struct Torn(usize);

impl Read for Torn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.0 == 0 {
            return Err(io::Error::other("lecture impossible"));
        }
        let n = buf.len().min(self.0);
        buf[..n].fill(1);
        self.0 -= n;
        Ok(n)
    }
}

#[test]
fn the_disk_refusing_stops_the_program_and_says_why() {
    let remote = Arc::new(MemoryRemote::default());
    remote.put("/b/f", &vec![2u8; 4 * 1024 * 1024]);
    let s = open(&companion(&remote));
    let read = s.read("/b/f", 0, &mut Full(300_000), &|| false);
    assert_eq!(read, Err(RemoteError::Local("disque plein".into())));
    let sent = s.write("/b/g", 0, &mut Torn(600_000), &|| false);
    assert_eq!(sent, Err(RemoteError::Local("lecture impossible".into())));
    // (the session goes on)
    assert_eq!(
        s.stat("/b/f").unwrap().map(|st| st.size),
        Some(4 * 1024 * 1024)
    );
}

#[test]
fn the_person_stopping_a_copy_stops_the_program() {
    let remote = Arc::new(MemoryRemote::default());
    remote.put("/b/f", &vec![2u8; 4 * 1024 * 1024]);
    let s = open(&companion(&remote));
    let stop = AtomicBool::new(false);
    let mut out = Stopper(&stop, 0);
    let read = s.read("/b/f", 0, &mut out, &|| stop.load(Ordering::Relaxed));
    assert!(read.is_err(), "{read:?}");
    assert!(out.1 < 4 * 1024 * 1024);
}

/// A disk that asks to stop once it has a piece.
struct Stopper<'a>(&'a AtomicBool, usize);

impl Write for Stopper<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.1 += buf.len();
        self.0.store(true, Ordering::Relaxed);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_other_operations_cross_the_wire() {
    let remote = Arc::new(MemoryRemote::default());
    remote.put("/b/a.txt", b"abc");
    remote.set_checks(true);
    let s = open(&companion(&remote));
    s.make_dir("/b/new").unwrap();
    assert_eq!(s.make_dir("/b/new"), Err(RemoteError::Exists));
    s.rename("/b/a.txt", "/b/new/a.txt").unwrap();
    s.duplicate("/b/new/a.txt", "/b/copie.txt", false, &|| false)
        .unwrap();
    assert_eq!(
        s.duplicate("/b/new/a.txt", "/b/copie.txt", false, &|| false),
        Err(RemoteError::Exists)
    );
    assert_eq!(remote.file("/b/copie.txt").unwrap(), b"abc");
    s.remove_file("/b/copie.txt").unwrap();
    assert!(!s.is_link("/b/new/a.txt").unwrap());
    let sum = s.check_file("/b/new/a.txt", 3).unwrap();
    assert_eq!(
        sum,
        remote
            .connect(&Access::direct(&s3(), None, None), &mut |_| {})
            .unwrap()
            .check_file("/b/new/a.txt", 3)
            .unwrap()
    );
    s.remove_file("/b/new/a.txt").unwrap();
    s.remove_dir("/b/new").unwrap();
    assert_eq!(s.stat("/b/new").unwrap(), None);
    assert_eq!(s.free_space("/b"), None);
}

#[test]
fn what_the_dates_are_worth_crosses_the_wire() {
    let remote = Arc::new(MemoryRemote::default());
    remote.put("/b/a.txt", b"abc");
    remote.put("/b/b.txt", b"abc");
    remote.put_date("/b/a.txt", 1_766_880_000_500);
    let s = open(&companion(&remote));
    assert_eq!(s.dates(), Dates::Exact);
    remote.set_listed_dates(Dates::Apart);
    assert_eq!(s.dates(), Dates::Apart);
    assert_eq!(s.file_date("/b/a.txt"), Ok(Some(1_766_880_000_500)));
    assert_eq!(s.file_date("/b/b.txt"), Ok(None));
}

#[test]
fn what_the_server_guarantees_crosses_the_wire() {
    let remote = Arc::new(MemoryRemote::default());
    let s = open(&companion(&remote));
    // (nothing said: nothing guaranteed)
    assert_eq!(s.conditions("/b"), Conditions::default());
    let both = Conditions {
        if_match: true,
        versions: true,
    };
    remote.set_conditions(both);
    assert_eq!(s.conditions("/b/photos"), both);
}

/// A source that says what it was opened with.
#[derive(Default)]
struct Told(std::sync::Mutex<Vec<String>>);

impl RemoteSource for Told {
    fn connect(
        &self,
        access: &Access<'_>,
        _: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        let hop = access.hop.expect("told of the bastion");
        let own = |s: Option<&Secret>| s.map(|s| s.expose().to_string());
        self.0.lock().unwrap().push(format!(
            "{} {:?} {} {:?} {:?} {:?}",
            hop.hop.server(),
            hop.hop.own_key(),
            hop.hop.name,
            own(hop.secret),
            hop.trust,
            own(access.secret),
        ));
        Err(Refusal::AtBastion {
            name: hop.hop.name.clone(),
            address: "bastion.exemple.fr:2222".into(),
            refusal: Box::new(Refusal::NeedsSecret { tried: None }),
        })
    }
}

#[test]
fn the_program_is_told_of_the_bastion_and_of_each_ones_secret() {
    let told = Arc::new(Told::default());
    let source = told.clone();
    let c = Companion::started_by(move || {
        let (from_hold, to_program) = io::pipe()?;
        let (from_program, to_hold) = io::pipe()?;
        let source: Arc<dyn RemoteSource> = source.clone();
        std::thread::spawn(move || serve(source, from_hold, to_hold));
        Ok((Box::new(from_program), Box::new(to_program), None))
    });
    let bastion = Bastion::read(&serde_json::json!({
        "id": "b1", "name": "Bastion prod", "host": "bastion.exemple.fr", "port": 2222,
        "user": "alice", "auth": "key", "key": "~/.ssh/id_bastion",
    }));
    let (hop, s3) = (Hop::from(&bastion.unwrap()), s3());
    let (of_bastion, of_server) = (Secret::new("phrase"), Secret::new("clé"));
    let access = Access {
        hop: Some(HopAccess {
            hop: &hop,
            secret: Some(&of_bastion),
            trust: Some("AB:CD"),
        }),
        ..Access::direct(&s3, Some(&of_server), None)
    };
    let refused = c.connect(&access, &mut |_| {}).err();
    assert_eq!(
        *told.0.lock().unwrap(),
        [
            "ssh://alice@bastion.exemple.fr:2222 Some(\"~/.ssh/id_bastion\") Bastion prod \
          Some(\"phrase\") Some(\"AB:CD\") Some(\"clé\")"
        ]
    );
    // what the bastion asks comes back as its own
    assert!(matches!(
        refused,
        Some(Refusal::AtBastion { refusal, .. }) if matches!(*refusal, Refusal::NeedsSecret { .. })
    ));
    let frame = format!("{:?}", super::wire::WireHop::of(&access.hop.unwrap()));
    assert!(!frame.contains("phrase"), "{frame}");
}

#[test]
fn a_program_missing_starts_nothing() {
    let dir = std::env::temp_dir().join(format!("hold-companion-{}", std::process::id()));
    let c = Companion::program(dir.join(S3_PROGRAM));
    let refused = c
        .connect(&Access::direct(&s3(), None, None), &mut |_| {})
        .err();
    assert_eq!(refused, Some(Refusal::ComponentMissing));
    assert!(!Beside::in_dir(&dir).installed(RemoteKind::S3));
    assert!(Beside::in_dir(&dir).installed(RemoteKind::Sftp));
}

#[test]
fn a_program_that_does_not_answer_is_silent() {
    // (it starts, reads nothing and says nothing)
    let mute = Companion::started_by(|| {
        let (from_hold, to_program) = io::pipe()?;
        let (from_program, to_hold) = io::pipe()?;
        std::thread::spawn(move || {
            let _keep = (from_hold, to_hold);
            std::thread::sleep(std::time::Duration::from_secs(super::HELLO_SECONDS + 2));
        });
        Ok((Box::new(from_program), Box::new(to_program), None))
    });
    let refused = mute
        .connect(&Access::direct(&s3(), None, None), &mut |_| {})
        .err();
    assert_eq!(refused, Some(Refusal::ComponentSilent));
    // (one that cannot start at all)
    let broken = Companion::started_by(|| Err(io::Error::other("pas de programme")));
    let refused = broken
        .connect(&Access::direct(&s3(), None, None), &mut |_| {})
        .err();
    assert_eq!(refused, Some(Refusal::ComponentSilent));
}

#[test]
fn a_program_that_died_is_started_again_at_the_next_connection() {
    let remote = Arc::new(MemoryRemote::default());
    let starts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (r, n) = (remote.clone(), starts.clone());
    let c = Companion::started_by(move || {
        let (from_hold, to_program) = io::pipe()?;
        let (from_program, to_hold) = io::pipe()?;
        let source: Arc<dyn RemoteSource> = r.clone();
        let first = n.fetch_add(1, Ordering::Relaxed) == 0;
        std::thread::spawn(move || {
            if first {
                // (it answers Hello and the connection, then dies)
                let mut input = io::BufReader::new(from_hold);
                let mut out = to_hold;
                for _ in 0..2 {
                    let Ok(Some((h, _))) = super::wire::receive(&mut input) else {
                        return;
                    };
                    let answer = match h.body {
                        super::wire::Body::Hello { .. } => super::wire::Body::Hi {
                            version: super::wire::VERSION,
                        },
                        _ => super::wire::Body::Connected { session: 1 },
                    };
                    let _ = super::wire::send(&mut out, h.id, &answer, &[]);
                }
            } else {
                let _ = serve(source, from_hold, to_hold);
            }
        });
        Ok((Box::new(from_program), Box::new(to_program), None))
    });
    let dead = open(&c);
    // (its listing fails as a silent server's; then the program is started again)
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(dead.list("/", 10, &|| false, &mut |_| {}).is_err());
    assert_eq!(dead.health(), Health::Lost { tries: 0 });
    remote.folder("/", vec![Entry::new("b", EntryKind::Dir, 0, 0, 0)]);
    let again = open(&c);
    assert_eq!(starts.load(Ordering::Relaxed), 2);
    let mut got = Vec::new();
    again
        .list("/", 10, &|| false, &mut |b| got.extend(b))
        .unwrap();
    assert_eq!(got.len(), 1);
}

#[test]
fn a_file_written_over_in_place_crosses_the_wire() {
    let remote = Arc::new(MemoryRemote::default());
    remote.put_dir("/b");
    remote.put("/b/a.txt", b"old");
    let s = open(&companion(&remote));
    // (a kind that renames: nothing in place, no ETag)
    assert!(!s.publishes_in_place());
    assert_eq!(s.tag("/b/a.txt"), Err(RemoteError::Unsupported));
    remote.set_in_place(true);
    assert!(s.publishes_in_place());
    let (stamp, etag) = s.tag("/b/a.txt").unwrap().unwrap();
    assert_eq!(
        (stamp.size, etag.as_str()),
        (3, MemoryRemote::etag_of(b"old").as_str())
    );
    assert_eq!(s.tag("/b/none.txt"), Ok(None));
    // a wrong ETag: refused, nothing written
    let wrong = s.put_over("/b/a.txt", Some("0000"), &mut &b"new"[..], &|| false);
    assert_eq!(wrong, Err(RemoteError::Changed));
    assert_eq!(remote.file("/b/a.txt").unwrap(), b"old");
    // the right one, then none at all
    assert_eq!(
        s.put_over("/b/a.txt", Some(&etag), &mut &b"new"[..], &|| false),
        Ok(3)
    );
    assert_eq!(remote.file("/b/a.txt").unwrap(), b"new");
    assert_eq!(
        s.put_over("/b/a.txt", None, &mut &b"newer"[..], &|| false),
        Ok(5)
    );
    assert_eq!(remote.file("/b/a.txt").unwrap(), b"newer");
    assert_eq!(
        s.put_over("/b/none.txt", None, &mut &b"x"[..], &|| false),
        Err(RemoteError::NotFound)
    );
}

#[test]
fn a_cut_upload_goes_on_across_the_wire() {
    use hold_engine::remote::PutWhen;
    let remote = Arc::new(MemoryRemote::default());
    remote.put_dir("/b");
    remote.set_in_place(true);
    remote.set_resumes(true);
    let s = open(&companion(&remote));
    let whole = b"abcdefgh";
    // nothing kept: from the start
    assert_eq!(s.resumable("/b/a.bin", "k1"), None);
    remote.cut_at(1);
    let cut = s.put_resumable(
        "/b/a.bin",
        &PutWhen::Absent,
        "k1",
        0,
        &mut &whole[..],
        &|| false,
    );
    assert_eq!(cut, Err(RemoteError::Lost));
    remote.set_health(Health::Open);
    // what the server kept, said through the companion, for this source only
    let kept = s.resumable("/b/a.bin", "k1").unwrap();
    assert!(kept > 0 && kept <= whole.len() as u64, "{kept}");
    assert_eq!(s.resumable("/b/a.bin", "another"), None);
    let rest = &whole[usize::try_from(kept).unwrap()..];
    assert_eq!(
        s.put_resumable(
            "/b/a.bin",
            &PutWhen::Absent,
            "k1",
            kept,
            &mut &rest[..],
            &|| false
        ),
        Ok(rest.len() as u64)
    );
    assert_eq!(remote.file("/b/a.bin").unwrap(), whole);
}

#[test]
fn a_long_copy_on_the_service_says_it_is_alive_until_it_is_done() {
    let remote = Arc::new(MemoryRemote::default());
    let s = open(&companion(&remote));
    s.make_dir("/b").unwrap();
    s.write("/b/a.bin", 0, &mut &b"abc"[..], &|| false).unwrap();
    // (longer than the program may stay silent: only its Alive frames keep it waited for)
    remote.duplicates_in(std::time::Duration::from_secs(super::SILENT_SECONDS + 2));
    s.duplicate("/b/a.bin", "/b/a (2).bin", false, &|| false)
        .unwrap();
    assert!(s.stat("/b/a (2).bin").unwrap().is_some());
}

#[test]
fn a_request_given_up_without_its_answer_is_stopped_in_the_program() {
    use super::wire::{self, Body, VERSION};
    // (a program that opens, then never answers a rename: it tells which request it was
    // told to stop)
    let (stopped, told) = std::sync::mpsc::channel();
    let silent = Companion::started_by(move || {
        let (from_hold, to_program) = io::pipe()?;
        let (from_program, mut to_hold) = io::pipe()?;
        let stopped = stopped.clone();
        std::thread::spawn(move || {
            let mut input = io::BufReader::new(from_hold);
            let mut renamed = None;
            while let Ok(Some((header, _))) = wire::receive(&mut input) {
                let answer = match header.body {
                    Body::Hello { .. } => Some(Body::Hi { version: VERSION }),
                    Body::Connect { .. } => Some(Body::Connected { session: 1 }),
                    Body::Rename { .. } => {
                        renamed = Some(header.id);
                        None
                    }
                    Body::Cancel if Some(header.id) == renamed => {
                        let _ = stopped.send(header.id);
                        None
                    }
                    _ => None,
                };
                if let Some(answer) = answer {
                    wire::send(&mut to_hold, header.id, &answer, &[]).unwrap();
                }
            }
        });
        Ok((Box::new(from_program), Box::new(to_program), None))
    });
    let s = open(&silent);
    assert_eq!(s.rename("/b/a.txt", "/b/b.txt"), Err(RemoteError::Lost));
    assert!(
        told.recv_timeout(std::time::Duration::from_secs(2)).is_ok(),
        "the program is told to stop it, rather than finish it unseen"
    );
}

/// A program that answers `Hello` and the connection, takes a request and its first piece,
/// then dies; `gone` once it has.
fn dying_after_a_piece(gone: &Arc<AtomicBool>) -> Companion {
    let gone = gone.clone();
    Companion::started_by(move || {
        let (from_hold, to_program) = io::pipe()?;
        let (from_program, to_hold) = io::pipe()?;
        let gone = gone.clone();
        std::thread::spawn(move || {
            let mut input = io::BufReader::new(from_hold);
            let mut out = to_hold;
            for _ in 0..2 {
                let Ok(Some((h, _))) = super::wire::receive(&mut input) else {
                    return;
                };
                let answer = match h.body {
                    super::wire::Body::Hello { .. } => super::wire::Body::Hi {
                        version: super::wire::VERSION,
                    },
                    _ => super::wire::Body::Connected { session: 1 },
                };
                let _ = super::wire::send(&mut out, h.id, &answer, &[]);
            }
            // (the request, then its first piece; no `Ack`)
            for _ in 0..2 {
                let _ = super::wire::receive(&mut input);
            }
            drop((input, out));
            gone.store(true, Ordering::Relaxed);
        });
        Ok((Box::new(from_program), Box::new(to_program), None))
    })
}

/// A file of one whole piece, whose next read waits for the program to die, then ends
/// (`Ok(0)`) or fails.
struct LastPiece {
    gone: Arc<AtomicBool>,
    given: usize,
    fails: bool,
}

impl Read for LastPiece {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.given < super::wire::CHUNK {
            let n = buf.len().min(super::wire::CHUNK - self.given);
            buf[..n].fill(3);
            self.given += n;
            return Ok(n);
        }
        while !self.gone.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // (time for Hold to see the program gone)
        std::thread::sleep(std::time::Duration::from_millis(300));
        if self.fails {
            Err(io::Error::other("lecture impossible"))
        } else {
            Ok(0)
        }
    }
}

/// The program dying before `End` (or the `Cancel` of a file that cannot be read) is sent:
/// the copy is lost, at once; it never turns round in a loop at 100 % of a core (review-qa,
/// M3).
#[test]
fn an_upload_whose_end_or_cancel_cannot_be_sent_is_lost() {
    for fails in [false, true] {
        let gone = Arc::new(AtomicBool::new(false));
        let s = open(&dying_after_a_piece(&gone));
        let (tx, rx) = std::sync::mpsc::channel();
        let source = LastPiece {
            gone: gone.clone(),
            given: 0,
            fails,
        };
        std::thread::spawn(move || {
            let mut source = source;
            let _ = tx.send(s.write("/b/f", 0, &mut source, &|| false));
        });
        let sent = rx.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(
            sent,
            Ok(Err(RemoteError::Lost)),
            "the read {}",
            if fails { "failing" } else { "ended" }
        );
    }
}
