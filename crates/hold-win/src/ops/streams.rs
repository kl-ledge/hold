//! The extra data (« données annexes ») a file has beside its content, in named streams, and the
//! disks that cannot keep it: FAT, exFAT, some shares.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard, GetVolumeInformationW,
    WIN32_FIND_STREAM_DATA,
};
use windows::Win32::System::SystemServices::FILE_NAMED_STREAMS;
use windows::core::PCWSTR;

use crate::exact;
use crate::wide::{from_wide, verbatim, wide};

/// The streams whose loss is not told: the content itself, and the mark « came from the Internet »,
/// which nearly every downloaded file has (the owner's choice, issue 173).
const NOT_TOLD: [&str; 2] = ["::$DATA", ":Zone.Identifier:$DATA"];

/// Whether the disk of the folder `dir`, which is there, cannot keep a file's extra data. `false`
/// when it does not say, and for a WSL distribution: it says so, but keeps `a.txt:note`, a file
/// beside `a.txt`.
pub fn loses_streams(dir: &Path) -> bool {
    if hold_core::path::is_wsl(dir) {
        return false;
    }
    let w = wide(crate::links::volume_of(dir));
    let mut flags = 0u32;
    // SAFETY: `w` is NUL-terminated UTF-16 and `flags` a valid place, both alive for the call.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw
    let told = unsafe {
        GetVolumeInformationW(PCWSTR(w.as_ptr()), None, None, None, Some(&mut flags), None)
    };
    told.is_ok() && flags & FILE_NAMED_STREAMS == 0
}

/// The disk the folder `dir`, which is there, is on, as a person reads it: `E:`, `\\nas\photos`, or the
/// folder it is mounted in, `C:\cles\bleue`. `None` when Windows does not say.
pub fn disk_name(dir: &Path) -> Option<String> {
    let volume = crate::links::volume_of(dir);
    let name = volume.trim_end_matches('\\');
    (!name.is_empty()).then(|| name.to_string())
}

/// The files of `sources`, themselves or under them, that have extra data; links are not followed.
/// What cannot be read is not among them; a source on a disk that keeps none is not looked into.
/// `None` once `stop` says so. Blocks on the disk.
pub fn with_streams(sources: &[PathBuf], stop: impl Fn() -> bool) -> Option<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut folders = Vec::new();
    let mut asked: Option<(PathBuf, bool)> = None;
    let mut look = |p: PathBuf, folders: &mut Vec<PathBuf>, kind: std::fs::FileType| {
        if kind.is_dir() {
            folders.push(p);
        } else if !kind.is_symlink() && has_streams(&p) {
            found.push(p);
        }
    };
    for s in sources {
        if stop() {
            return None;
        }
        // (thousands of items are mostly of one folder: its disk is asked once)
        let up = s.parent().unwrap_or(s);
        if asked.as_ref().is_none_or(|(of, _)| of != up) {
            asked = Some((up.to_path_buf(), loses_streams(up)));
        }
        if asked.as_ref().is_some_and(|(_, none)| *none) {
            continue;
        }
        if let Ok(m) = exact::symlink_metadata(s) {
            look(s.clone(), &mut folders, m.file_type());
        }
    }
    while let Some(dir) = folders.pop() {
        let Ok(entries) = exact::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if stop() {
                return None;
            }
            if let Ok(kind) = entry.file_type() {
                look(entry.path(), &mut folders, kind);
            }
        }
    }
    Some(found)
}

/// How many files of the copy at `to` of `from` have extra data in the original; links are not
/// followed. The copy is what is walked: one stopped early costs what it copied, not all of `from`.
pub fn left_behind(from: &Path, to: &Path) -> u64 {
    if from.parent().is_some_and(loses_streams) {
        return 0;
    }
    let mut n = 0;
    let mut look = |from: PathBuf, to: PathBuf, kind: std::fs::FileType, folders: &mut Vec<_>| {
        if kind.is_dir() {
            folders.push((from, to));
        } else if !kind.is_symlink() && has_streams(&from) {
            n += 1;
        }
    };
    let mut folders = Vec::new();
    if let Ok(m) = exact::symlink_metadata(to) {
        look(
            from.to_path_buf(),
            to.to_path_buf(),
            m.file_type(),
            &mut folders,
        );
    }
    while let Some((from, to)) = folders.pop() {
        for entry in exact::read_dir(&to).into_iter().flatten().flatten() {
            if let Ok(kind) = entry.file_type() {
                look(
                    from.join(entry.file_name()),
                    entry.path(),
                    kind,
                    &mut folders,
                );
            }
        }
    }
    n
}

/// Whether `file` has a stream whose loss is told.
fn has_streams(file: &Path) -> bool {
    struct Find(HANDLE);
    impl Drop for Find {
        fn drop(&mut self) {
            // SAFETY: the handle is the one `FindFirstStreamW` gave, closed once, here.
            // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findclose
            let _ = unsafe { FindClose(self.0) };
        }
    }
    let w = wide(verbatim(file).as_os_str());
    let mut data = WIN32_FIND_STREAM_DATA::default();
    // SAFETY: `w` is NUL-terminated UTF-16; `data` is the structure this level of information
    // writes. Both live through the call.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findfirststreamw
    let first = unsafe {
        FindFirstStreamW(
            PCWSTR(w.as_ptr()),
            FindStreamInfoStandard,
            (&raw mut data).cast(),
            None,
        )
    };
    let Ok(first) = first else { return false };
    let find = Find(first);
    loop {
        let name = from_wide(&data.cStreamName);
        if !NOT_TOLD.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            return true;
        }
        // SAFETY: as above, with the open search handle.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findnextstreamw
        if unsafe { FindNextStreamW(find.0, (&raw mut data).cast()) }.is_err() {
            return false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_with_extra_data_are_found() {
        let dir = std::env::temp_dir().join(format!("hold-streams-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(r"d\e")).unwrap();
        let file = |name: &str, streams: &[&str]| {
            let p = dir.join(name);
            std::fs::write(&p, "x").unwrap();
            for s in streams {
                std::fs::write(format!("{}:{s}", p.display()), "note").unwrap();
            }
            p
        };
        let mark = "Zone.Identifier";
        let plain = file("simple.txt", &[]);
        let from_web = file("web.txt", &[mark]);
        let noted = file("note.txt", &["note"]);
        let both = file(r"d\e\deux.txt", &[mark, "note"]);
        file(r"d\simple.txt", &[]);
        let sources = [
            plain,
            from_web,
            noted.clone(),
            dir.join("d"),
            dir.join("absent"),
        ];
        assert_eq!(with_streams(&sources, || false), Some(vec![noted, both]));
        assert_eq!(with_streams(&sources, || true), None);
        // (a copy stopped early, and what the person had there)
        let copy = dir.join("copie");
        std::fs::create_dir_all(copy.join("e")).unwrap();
        for name in [r"e\deux.txt", "simple.txt", "autre.txt"] {
            std::fs::write(copy.join(name), "x").unwrap();
        }
        assert_eq!(left_behind(&dir.join("d"), &copy), 1);
        assert_eq!(left_behind(&dir.join("note.txt"), &dir.join("absent")), 0);
        assert!(!loses_streams(&dir), "NTFS keeps them");
        let on = disk_name(&dir).unwrap();
        assert!(on.len() == 2 && on.ends_with(':'), "{on}");
        assert!(!loses_streams(Path::new(r"\\wsl.localhost\Ubuntu\tmp")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
