//! Reading a file for the preview without standing in anyone's way: other programs may
//! write, rename or delete it meanwhile.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use crate::wide::verbatim;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

/// How much is read before asking whether the file is still wanted.
const CHUNK: u64 = 1 << 20;

/// The start of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// The bytes read.
    pub bytes: Vec<u8>,
    /// How long the file itself says it is, once they were read. Its folder may say
    /// otherwise: Windows does not keep the size there up to date while a program writes the
    /// file.
    pub size: u64,
}

impl Head {
    /// Whether the file goes on after the bytes read.
    pub fn is_cut(&self) -> bool {
        (self.bytes.len() as u64) < self.size
    }
}

/// The first `max` bytes of the file at `path`, or all of it when it is shorter; what was
/// read so far once `cancelled` says yes. The file is shared for reading, writing and
/// deleting while it is read.
///
/// Reading a file that is online only downloads it: see [`is_online_only`] first.
pub fn read_head(path: &Path, max: u64, cancelled: &dyn Fn() -> bool) -> io::Result<Head> {
    let mut file = open_shared(path)?;
    let mut bytes = Vec::new();
    while !cancelled() {
        let left = max - bytes.len() as u64;
        // (`read_to_end` goes on after a short read: only the end of the file gives nothing)
        let read = (&mut file).take(left.min(CHUNK)).read_to_end(&mut bytes)?;
        if read == 0 {
            break;
        }
    }
    // (a file that shrank since is still as long as what was read of it)
    let size = file.metadata()?.len().max(bytes.len() as u64);
    Ok(Head { bytes, size })
}

/// Whether a file's attributes say its content lives only in the cloud (OneDrive and the
/// like): reading it would download it.
pub fn is_online_only(attrs: u32) -> bool {
    let cloud = FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    attrs & cloud.0 != 0
}

/// Opens `path`, that very name ([`verbatim`], so a path past 260 characters too), for
/// reading, shared for reading, writing and deleting: nobody is stopped by the reading.
///
/// Reading a file that is online only downloads it: see [`is_online_only`] first.
pub fn open_shared(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .open(verbatim(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("hold-read-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_head_stops_at_the_limit_or_the_end() {
        let dir = temp("head");
        let file = dir.join("a.txt");
        std::fs::write(&file, b"0123456789").unwrap();
        let read = |max| read_head(&file, max, &|| false).unwrap().bytes;
        assert_eq!(read(4), b"0123");
        assert_eq!(read(10), b"0123456789");
        assert_eq!(read(u64::MAX), b"0123456789");
        assert_eq!(read(0), b"");
        assert!(
            read_head(&dir, 4, &|| false).is_err(),
            "a folder has no bytes"
        );
        let gone = read_head(&dir.join("nulle-part"), 4, &|| false).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_long_reading_stops_when_it_is_no_longer_wanted() {
        let dir = temp("cancel");
        let file = dir.join("a.bin");
        let bytes: Vec<u8> = (0..3 * CHUNK + 5).map(|n| (n % 251) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        assert!(read_head(&file, u64::MAX, &|| false).unwrap().bytes == bytes);
        let head = read_head(&file, CHUNK + 7, &|| false).unwrap();
        assert!(head.bytes == bytes[..CHUNK as usize + 7]);
        assert_eq!(head.size, bytes.len() as u64);
        let asked = std::cell::Cell::new(0);
        let after_one = || asked.replace(asked.get() + 1) >= 1;
        let read = read_head(&file, u64::MAX, &after_one).unwrap();
        assert_eq!(read.bytes.len() as u64, CHUNK);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reading_does_not_lock_the_file() {
        let dir = temp("lock");
        let file = dir.join("a.txt");
        std::fs::write(&file, b"0123456789").unwrap();
        // a program that is writing the file does not stop it from being read
        let mut writer = OpenOptions::new().append(true).open(&file).unwrap();
        writer.write_all(b"ab").unwrap();
        let head = read_head(&file, 64, &|| false).unwrap();
        assert_eq!((&head.bytes[..], head.size), (&b"0123456789ab"[..], 12));
        drop(writer);
        // and the file goes while it is read, which goes on
        let mut reading = open_shared(&file).unwrap();
        let mut first = [0; 4];
        reading.read_exact(&mut first).unwrap();
        std::fs::write(&file, b"9876543210").unwrap();
        let moved = dir.join("b.txt");
        std::fs::rename(&file, &moved).unwrap();
        std::fs::remove_file(&moved).unwrap();
        assert!(!moved.exists());
        let mut rest = Vec::new();
        reading.read_to_end(&mut rest).unwrap();
        assert_eq!((&first, rest.as_slice()), (b"0123", &b"543210"[..]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows drops a final dot or space from a plain path: another file's name.
    #[test]
    fn a_name_ending_in_a_dot_or_a_space_is_read_itself() {
        let dir = verbatim(&temp("dot"));
        for name in ["a.txt", "a.txt.", "a.txt ", r"d\b.txt", r"d.\b.txt"] {
            let file = dir.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, name).unwrap();
        }
        // asked by its plain path, as the list gives it
        let plain = std::env::temp_dir().join(dir.file_name().unwrap());
        for name in ["a.txt", "a.txt.", "a.txt ", r"d\b.txt", r"d.\b.txt"] {
            let mut path = plain.clone().into_os_string();
            path.push(r"\");
            path.push(name);
            let head = read_head(Path::new(&path), 64, &|| false).unwrap();
            assert_eq!(String::from_utf8(head.bytes).unwrap(), name);
        }
        std::fs::remove_file(dir.join("a.txt")).unwrap();
        let gone = read_head(&plain.join("a.txt"), 64, &|| false).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn online_only_attributes_are_known() {
        assert!(is_online_only(0x40_0000));
        assert!(is_online_only(0x40000 | 0x20));
        assert!(is_online_only(0x1000));
        assert!(!is_online_only(0x20));
        assert!(!is_online_only(0));
    }
}
