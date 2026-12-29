//! The reading of « Comparer deux fichiers » on real `hold-*` files: whole, too big (sparse
//! files: nothing written on the disk), not read, stopped.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::remote::{Connection, ConnectionId, RemoteKind, RemoteLocation};

use super::*;
use crate::compare::Servers;
use crate::lister::DirSource;
use crate::remote::{Access, MemoryRemote, RemoteDirs};

/// A folder of its own under the temporary folder, emptied when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("hold-compare-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    /// `len` bytes of 0 but `byte` at `at`, without writing them (a sparse file).
    fn big(&self, name: &str, len: u64, byte: Option<(u64, u8)>) -> PathBuf {
        use std::io::{Seek, SeekFrom, Write};
        let path = self.0.join(name);
        let mut file = File::create(&path).unwrap();
        if let Some((at, byte)) = byte {
            file.seek(SeekFrom::Start(at)).unwrap();
            file.write_all(&[byte]).unwrap();
        }
        file.set_len(len).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        // (Windows does not delete a file « en lecture seule »)
        if let Ok(entries) = fs::read_dir(&self.0) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    let mut may = meta.permissions();
                    #[allow(clippy::permissions_set_readonly_false)] // (a test's own file)
                    may.set_readonly(false);
                    let _ = fs::set_permissions(entry.path(), may);
                }
            }
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn job(left: &Path, right: &Path) -> CompareFilesJob {
    CompareFilesJob {
        token: 7,
        left: left.to_path_buf(),
        right: right.to_path_buf(),
    }
}

fn go(left: &Path, right: &Path) -> FilesRead {
    read(
        &job(left, right),
        None,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .expect("not stopped")
}

#[test]
fn two_texts_are_read_whole_with_their_facts() {
    let dir = Dir::new("whole");
    let a = dir.file("a.txt", b"un\ndeux\n");
    let b = dir.file("b.txt", b"un\ntrois\n");
    let mut may = fs::metadata(&b).unwrap().permissions();
    may.set_readonly(true);
    fs::set_permissions(&b, may).unwrap();
    let FilesRead::Both { left, right } = go(&a, &b) else {
        panic!("both read whole");
    };
    assert_eq!(left.1, b"un\ndeux\n");
    assert_eq!(right.1, b"un\ntrois\n");
    assert_eq!((left.0.size, right.0.size), (8, 9));
    assert_eq!((left.0.read_only, right.0.read_only), (false, true));
    // (a date of this century, in milliseconds)
    assert!(left.0.modified_ms > 1_700_000_000_000, "{:?}", left.0);
}

#[test]
fn one_over_16_mb_gives_only_the_first_byte_that_differs() {
    let dir = Dir::new("big");
    let over = MAX_TEXT + 1;
    let a = dir.big("a.bin", over, Some((1_042, 7)));
    let b = dir.big("b.bin", over, None);
    let small = dir.file("c.bin", &[0; 10]);
    let at = |left: &Path, right: &Path| match go(left, right) {
        FilesRead::TooBig {
            left,
            right,
            first_difference,
        } => (left.size, right.size, first_difference),
        other => panic!("too big: {other:?}"),
    };
    assert_eq!(at(&a, &b), (over, over, Some(1_042)));
    assert_eq!(at(&b, &b), (over, over, None));
    // one small, the other too big: the end of the small one is where they differ
    assert_eq!(at(&small, &b), (10, over, Some(10)));
    // exactly 16 MB: still read whole
    let limit = dir.big("d.bin", MAX_TEXT, None);
    assert!(matches!(go(&limit, &small), FilesRead::Both { .. }));
}

#[test]
fn the_first_difference_across_pieces() {
    let stop = AtomicBool::new(false);
    let a = vec![1u8; PIECE * 2 + 5];
    let mut b = a.clone();
    let first = |x: &[u8], y: &[u8]| first_difference(&mut &x[..], &mut &y[..], &stop).unwrap();
    assert_eq!(first(&a, &b), Some(None));
    b[PIECE + 3] = 0;
    assert_eq!(first(&a, &b), Some(Some(PIECE as u64 + 3)));
    assert_eq!(first(&a, &a[..PIECE * 2]), Some(Some(PIECE as u64 * 2)));
    assert_eq!(first(&[], &[]), Some(None));
}

#[test]
fn a_reading_that_fails_as_it_goes_names_the_file_that_failed() {
    // (review m2) the right one fails after its first piece: it is the one named
    struct Fails(usize);
    impl Read for Fails {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0 {
                0 => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
                _ => {
                    let n = buf.len().min(self.0);
                    buf[..n].fill(1);
                    self.0 -= n;
                    Ok(n)
                }
            }
        }
    }
    let stop = AtomicBool::new(false);
    let a = vec![1u8; PIECE * 3];
    let failed = first_difference(&mut &a[..], &mut Fails(PIECE), &stop).unwrap_err();
    assert_eq!(
        (failed.0, failed.1.kind()),
        (FileSide::Right, io::ErrorKind::PermissionDenied)
    );
    let failed = first_difference(&mut Fails(10), &mut &a[..], &stop).unwrap_err();
    assert_eq!(failed.0, FileSide::Left);
}

#[test]
fn a_file_not_read_says_why_with_its_name() {
    let dir = Dir::new("failed");
    let a = dir.file("a.txt", b"x");
    let gone = dir.0.join("parti.txt");
    let FilesRead::Failed { reason } = go(&a, &gone) else {
        panic!("not read");
    };
    assert_eq!(reason, "« parti.txt », à droite, est introuvable.");
    let FilesRead::Failed { reason } = go(&dir.0, &a) else {
        panic!("a folder is not read");
    };
    assert!(
        reason.starts_with('«') && reason.ends_with("», à gauche, est un dossier."),
        "{reason}"
    );
}

#[test]
fn a_reading_stopped_gives_nothing() {
    let dir = Dir::new("stopped");
    let a = dir.file("a.txt", b"x");
    let big = dir.big("b.bin", MAX_TEXT + 1, None);
    let stop = AtomicBool::new(true);
    assert_eq!(read(&job(&a, &a), None, &stop, &mut |_| {}), None);
    assert_eq!(read(&job(&big, &big), None, &stop, &mut |_| {}), None);
}

/// A bin of the test's own, a folder of its `hold-*` folder: never the owner's Recycle Bin.
struct FakeBin {
    at: PathBuf,
    refuses: bool,
    takes: bool,
}

impl FakeBin {
    fn new(dir: &Dir) -> Self {
        let at = dir.0.join("bin");
        fs::create_dir_all(&at).unwrap();
        Self {
            at,
            refuses: false,
            takes: true,
        }
    }

    fn held(&self) -> Vec<Vec<u8>> {
        (fs::read_dir(&self.at).unwrap().flatten())
            .map(|e| fs::read(e.path()).unwrap())
            .collect()
    }
}

impl Bin for FakeBin {
    fn refuses(&self, _: &Path) -> bool {
        self.refuses
    }

    fn recycle(&self, path: &Path) -> bool {
        self.takes && fs::rename(path, self.at.join(path.file_name().unwrap())).is_ok()
    }
}

/// What « Enregistrer » writes of `path`, read as it is now.
fn save_job(path: &Path, bytes: &[u8], force: bool) -> CompareFilesSave {
    CompareFilesSave {
        path: path.to_path_buf(),
        side: FileSide::Left,
        bytes: bytes.to_vec(),
        facts: facts(&fs::metadata(path).unwrap()),
        force,
        text: hold_core::compare_files::decode(bytes).unwrap(),
    }
}

/// The names in `dir` (its bin aside).
fn names(dir: &Dir) -> Vec<String> {
    let mut names: Vec<String> = (fs::read_dir(&dir.0).unwrap().flatten())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "bin")
        .collect();
    names.sort();
    names
}

#[test]
fn a_save_puts_the_new_bytes_in_place_and_the_old_ones_in_the_bin() {
    let dir = Dir::new("save");
    let bin = FakeBin::new(&dir);
    let a = dir.file("a.txt", b"un\r\ndeux\r\n");
    let job = save_job(&a, b"un\r\nDEUX\r\ntrois\r\n", false);
    let Written::Saved(now) = save(&job, &bin) else {
        panic!("not written");
    };
    assert_eq!(fs::read(&a).unwrap(), b"un\r\nDEUX\r\ntrois\r\n");
    assert_eq!(now, facts(&fs::metadata(&a).unwrap()));
    assert_eq!(bin.held(), [b"un\r\ndeux\r\n".to_vec()]);
    assert_eq!(names(&dir), ["a.txt"], "no hidden file left");
}

#[test]
fn a_file_changed_on_the_disk_is_not_written_unless_forced() {
    let dir = Dir::new("save-changed");
    let bin = FakeBin::new(&dir);
    let a = dir.file("a.txt", b"un\n");
    let job = save_job(&a, b"deux\n", false);
    fs::write(&a, b"autre chose\n").unwrap();
    let Written::ChangedOnDisk {
        modified_ms,
        now_ms,
    } = save(&job, &bin)
    else {
        panic!("written over a change");
    };
    assert_eq!(modified_ms, facts(&fs::metadata(&a).unwrap()).modified_ms);
    assert!(now_ms >= modified_ms);
    assert_eq!(fs::read(&a).unwrap(), b"autre chose\n");
    assert!(bin.held().is_empty());
    // « Enregistrer quand même »: the version changed elsewhere goes to the bin
    let forced = CompareFilesSave { force: true, ..job };
    assert!(matches!(save(&forced, &bin), Written::Saved(_)));
    assert_eq!(fs::read(&a).unwrap(), b"deux\n");
    assert_eq!(bin.held(), [b"autre chose\n".to_vec()]);
}

#[test]
fn a_drive_without_a_bin_asks_first_then_loses_the_old_version() {
    let dir = Dir::new("save-no-bin");
    let mut bin = FakeBin::new(&dir);
    bin.refuses = true;
    let a = dir.file("a.txt", b"un\n");
    let job = save_job(&a, b"deux\n", false);
    assert_eq!(save(&job, &bin), Written::NoRecycleBin);
    assert_eq!(fs::read(&a).unwrap(), b"un\n");
    assert_eq!(names(&dir), ["a.txt"]);
    let forced = CompareFilesSave { force: true, ..job };
    assert!(matches!(save(&forced, &bin), Written::Saved(_)));
    assert_eq!(fs::read(&a).unwrap(), b"deux\n");
    assert!(bin.held().is_empty());
    assert_eq!(names(&dir), ["a.txt"]);
    // a bin that says it takes it, then does not: the old version is kept
    let (mut bin, job) = (FakeBin::new(&dir), save_job(&a, b"trois\n", false));
    bin.takes = false;
    assert_eq!(save(&job, &bin), Written::NoRecycleBin);
    assert_eq!(fs::read(&a).unwrap(), b"deux\n");
    assert_eq!(names(&dir), ["a.txt"]);
}

#[test]
fn a_save_refused_says_why_and_writes_nothing() {
    let dir = Dir::new("save-refused");
    let bin = FakeBin::new(&dir);
    let a = dir.file("a.txt", b"un\n");
    let job = save_job(&a, b"deux\n", true);
    let mut ro = fs::metadata(&a).unwrap().permissions();
    ro.set_readonly(true);
    fs::set_permissions(&a, ro).unwrap();
    assert_eq!(
        save(&job, &bin),
        Written::Failed("« a.txt », à gauche, est en lecture seule.".into()),
        "never, even forced"
    );
    assert_eq!(fs::read(&a).unwrap(), b"un\n");
    let gone = CompareFilesSave {
        path: dir.0.join("parti.txt"),
        ..job
    };
    assert_eq!(
        save(&gone, &bin),
        Written::Failed("« parti.txt » est introuvable.".into())
    );
    assert_eq!(names(&dir), ["a.txt"]);
}

#[test]
fn a_rename_refused_for_a_moment_is_tried_again() {
    // (a file another program holds without letting it move: an indexer, an antivirus…)
    let dir = Dir::new("save-in-use");
    let bin = FakeBin::new(&dir);
    let a = dir.file("a.txt", b"un\n");
    let job = save_job(&a, b"deux\n", false);
    let mut tries = 0;
    let mut rename = |from: &Path, to: &Path| {
        tries += 1;
        if tries == 1 {
            // ERROR_SHARING_VIOLATION
            return Err(io::Error::from_raw_os_error(32));
        }
        fs::rename(from, to)
    };
    assert!(matches!(
        save_with(&job, &bin, &mut rename),
        Written::Saved(_)
    ));
    assert_eq!(tries, 2);
    assert_eq!(fs::read(&a).unwrap(), b"deux\n");
    assert_eq!(names(&dir), ["a.txt"]);
}

#[cfg(windows)]
#[test]
fn a_hidden_file_stays_hidden_once_saved() {
    use std::os::windows::fs::MetadataExt;
    use std::process::Command;
    let attrs = |p: &Path| fs::metadata(p).unwrap().file_attributes() & 0x6;
    let dir = Dir::new("save-hidden");
    let bin = FakeBin::new(&dir);
    let a = dir.file("a.txt", b"un\n");
    let ok = Command::new("attrib")
        .args(["+h", "+s"])
        .arg(&a)
        .status()
        .unwrap();
    assert!(ok.success());
    // HIDDEN | SYSTEM
    assert_eq!(attrs(&a), 0x6);
    let job = save_job(&a, b"deux\n", false);
    assert!(matches!(save(&job, &bin), Written::Saved(_)));
    assert_eq!(fs::read(&a).unwrap(), b"deux\n");
    assert_eq!(attrs(&a), 0x6);
    // on a drive without a bin, « quand même »: the new file takes the old one's place
    let mut bin = FakeBin::new(&dir);
    bin.refuses = true;
    let job = save_job(&a, b"trois\n", true);
    assert!(matches!(save(&job, &bin), Written::Saved(_)));
    assert_eq!(fs::read(&a).unwrap(), b"trois\n");
    assert_eq!(attrs(&a), 0x6);
}

#[test]
fn a_save_beside_another_s_hidden_files_takes_a_name_of_its_own() {
    // (an extraction's, a kept new version's, another Hold's of the same number: review-qa M1)
    let dir = Dir::new("save-beside-others");
    let bin = FakeBin::new(&dir);
    let a = dir.file("a.txt", b"un\n");
    let pid = std::process::id();
    let mut others = Vec::new();
    for n in 0..64 {
        for name in [
            format!(".hold-{pid}-{n}.tmp"),
            format!(".hold-{pid}-c{n}.tmp"),
        ] {
            others.push(dir.file(&name, name.as_bytes()));
        }
    }
    let job = save_job(&a, b"deux\n", false);
    assert!(matches!(save(&job, &bin), Written::Saved(_)));
    assert_eq!(fs::read(&a).unwrap(), b"deux\n");
    for other in &others {
        let name = other.file_name().unwrap().to_string_lossy();
        assert_eq!(
            fs::read(other).unwrap(),
            name.as_bytes(),
            "{name} untouched"
        );
    }
    assert_eq!(
        names(&dir).len(),
        1 + others.len(),
        "no hidden file of its own left"
    );
}

/// The sessions of one connection to `remote`, open.
fn open_server(remote: &Arc<MemoryRemote>) -> RemoteDirs {
    struct NoDisk;
    impl DirSource for NoDisk {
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
    let dirs = RemoteDirs::new(Arc::new(NoDisk), remote.clone());
    let c = Connection::new(ConnectionId::Saved(1), "vps-prod", RemoteKind::Sftp);
    dirs.open(&Access::direct(&c, None, None), 1, &mut |_| {})
        .unwrap();
    dirs
}

fn on_server(path: &str) -> PathBuf {
    RemoteLocation {
        kind: RemoteKind::Sftp,
        connection: ConnectionId::Saved(1),
        path: path.into(),
    }
    .to_path()
    .unwrap()
}

/// What is read of `left` and `right` through `dirs`, and the last bytes told downloaded.
fn go_server(dirs: &RemoteDirs, dir: &Dir, left: &Path, right: &Path) -> (FilesRead, (u64, u64)) {
    let mut told = (0, 0);
    let servers = Servers {
        dirs,
        scratch: &dir.0,
    };
    let read = read(
        &job(left, right),
        Some(servers),
        &AtomicBool::new(false),
        &mut |progress| {
            if let FilesProgress::Received { done, total } = progress {
                told = (done, total);
            }
        },
    )
    .expect("not stopped");
    (read, told)
}

#[test]
fn a_file_of_a_server_is_read_with_the_size_to_download_said() {
    let dir = Dir::new("serveur");
    let left = dir.file("a.txt", b"un\ndeux\n");
    let remote = Arc::new(MemoryRemote::new(&[]));
    remote.put("/www/a.txt", b"un\ntrois\n");
    let dirs = open_server(&remote);
    let (read, told) = go_server(&dirs, &dir, &left, &on_server("/www/a.txt"));
    let FilesRead::Both { left, right } = read else {
        panic!("{read:?}");
    };
    assert_eq!(left.1, b"un\ndeux\n");
    assert_eq!(right.1, b"un\ntrois\n");
    assert_eq!(right.0.size, 9);
    assert_eq!(told, (0, 9), "told before the download");
}

#[test]
fn a_file_over_the_limit_on_a_server_is_compared_as_it_comes() {
    let dir = Dir::new("serveur-gros");
    let len = MAX_TEXT + 10;
    let left = dir.big("g.bin", len, Some((MAX_TEXT, 1)));
    let right = dir.big("d.bin", len, None);
    let remote = Arc::new(MemoryRemote::new(&[]));
    remote.put("/www/pareil.bin", &fs::read(&left).unwrap());
    remote.put("/www/court.bin", &vec![0; MAX_TEXT as usize + 3]);
    let dirs = open_server(&remote);
    let first = |read: FilesRead| match read {
        FilesRead::TooBig {
            first_difference, ..
        } => first_difference,
        other => panic!("{other:?}"),
    };
    // the same, a byte that differs, and a shorter one; one server's file and two
    let same = on_server("/www/pareil.bin");
    assert_eq!(first(go_server(&dirs, &dir, &left, &same).0), None);
    assert_eq!(
        first(go_server(&dirs, &dir, &same, &right).0),
        Some(MAX_TEXT)
    );
    let short = on_server("/www/court.bin");
    assert_eq!(
        first(go_server(&dirs, &dir, &right, &short).0),
        Some(MAX_TEXT + 3)
    );
    assert_eq!(
        first(go_server(&dirs, &dir, &same, &short).0),
        Some(MAX_TEXT)
    );
    assert_eq!(first(go_server(&dirs, &dir, &same, &same).0), None);
    // nothing left of what passed from one server to the other
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
}

#[test]
fn a_file_missing_on_a_server_or_a_server_lost_is_said_by_its_side() {
    let dir = Dir::new("serveur-perdu");
    let left = dir.file("a.txt", b"a");
    let remote = Arc::new(MemoryRemote::new(&[]));
    remote.put("/www/a.txt", b"a");
    let dirs = open_server(&remote);
    let said = |read: FilesRead| match read {
        FilesRead::Failed { reason } => reason,
        other => panic!("{other:?}"),
    };
    let missing = on_server("/www/absent.txt");
    assert_eq!(
        said(go_server(&dirs, &dir, &left, &missing).0),
        "« absent.txt », à droite, est introuvable."
    );
    remote.cut_at(0);
    assert_eq!(
        said(go_server(&dirs, &dir, &left, &on_server("/www/a.txt")).0),
        "« a.txt », à droite : connexion perdue."
    );
}
