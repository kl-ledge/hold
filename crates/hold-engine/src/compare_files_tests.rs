//! The reading of « Comparer deux fichiers » on real `hold-*` files: whole, too big (sparse
//! files: nothing written on the disk), not read, stopped.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::*;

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
    read(&job(left, right), &AtomicBool::new(false)).expect("not stopped")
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
    assert_eq!(reason, "« parti.txt » est introuvable.");
    let FilesRead::Failed { reason } = go(&dir.0, &a) else {
        panic!("a folder is not read");
    };
    assert!(
        reason.starts_with('«') && reason.ends_with("» est un dossier."),
        "{reason}"
    );
}

#[test]
fn a_reading_stopped_gives_nothing() {
    let dir = Dir::new("stopped");
    let a = dir.file("a.txt", b"x");
    let big = dir.big("b.bin", MAX_TEXT + 1, None);
    let stop = AtomicBool::new(true);
    assert_eq!(read(&job(&a, &a), &stop), None);
    assert_eq!(read(&job(&big, &big), &stop), None);
}
