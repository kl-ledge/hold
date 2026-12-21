//! Walking a folder for its size with `FindFirstFileExW`, off the window's thread (the size
//! service's workers call it).
//!
//! Every file counts, hidden and system ones included. Links, junctions and mount points are
//! not followed: a folder that is one is not walked into, nor walked when it is the folder
//! asked for. Other reparse points are walked: a OneDrive folder or file not on the disk
//! (a cloud placeholder) counts as the others. A subfolder that cannot be read makes the size
//! partial.

use std::path::{Path, PathBuf};

use hold_core::entry::attrs;
use hold_core::listing::FolderSize;
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, GetLastError};
use windows::Win32::Storage::FileSystem::{
    FIND_FIRST_EX_FLAGS, FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExInfoStandard,
    FindNextFileW, WIN32_FIND_DATAW,
};

use crate::listing::{asks_again_plainly, find_first};
use crate::wide::{from_wide, long_path};

/// How many entries are read between two questions to `cancelled`.
const ASK_EVERY: u32 = 512;

/// What `dir` weighs, its subfolders included. `cancelled` is asked between folders and every
/// [`ASK_EVERY`] entries; when it says yes the walk stops and returns what it found, marked
/// partial (the caller drops it). A folder, `dir` itself included, that cannot be read makes
/// the size partial.
pub fn folder_size(dir: &Path, cancelled: &dyn Fn() -> bool) -> FolderSize {
    let mut size = FolderSize::default();
    // a link asked for (std's `is_symlink` is a name surrogate reparse point: symbolic links,
    // junctions, mount points): not followed, nothing counted
    if std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return size;
    }
    let mut todo = vec![dir.to_path_buf()];
    let mut seen = 0u32;
    while let Some(folder) = todo.pop() {
        if cancelled() {
            size.partial = true;
            break;
        }
        let stopped = walk_one(&folder, &mut size, &mut todo, &mut || {
            seen += 1;
            seen.is_multiple_of(ASK_EVERY) && cancelled()
        });
        if stopped {
            size.partial = true;
            break;
        }
    }
    size
}

/// Adds the files of `folder` to `size` and its subfolders to `todo`. Returns true when
/// `stop` said yes.
fn walk_one(
    folder: &Path,
    size: &mut FolderSize,
    todo: &mut Vec<PathBuf>,
    stop: &mut dyn FnMut() -> bool,
) -> bool {
    let mut pattern = long_path(folder);
    pattern.pop(); // NUL
    if pattern.last() != Some(&(b'\\' as u16)) {
        pattern.push(b'\\' as u16);
    }
    pattern.push(b'*' as u16);
    pattern.push(0);

    let mut data = WIN32_FIND_DATAW::default();
    let first = match find_first(
        &pattern,
        &mut data,
        FindExInfoBasic,
        FIND_FIRST_EX_LARGE_FETCH,
    ) {
        Err(code) if asks_again_plainly(code) => find_first(
            &pattern,
            &mut data,
            FindExInfoStandard,
            FIND_FIRST_EX_FLAGS(0),
        ),
        other => other,
    };
    let handle = match first {
        Ok(h) => h,
        // ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES: an empty root, or a folder not there
        // at all (one missing level under an existing one), told apart by asking for it
        Err(2 | 18) if std::fs::metadata(folder).is_ok_and(|m| m.is_dir()) => return false,
        // denied, gone since, unreadable: what it holds is not counted
        Err(_) => {
            size.partial = true;
            return false;
        }
    };
    let stopped = loop {
        add(folder, &data, size, todo);
        if stop() {
            break true;
        }
        // SAFETY: `handle` is the open search of this loop; `data` is a live WIN32_FIND_DATAW.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findnextfilew
        if unsafe { FindNextFileW(handle, &mut data) }.is_err() {
            // SAFETY: the last error of the failed call just above.
            // https://learn.microsoft.com/windows/win32/api/errhandlingapi/nf-errhandlingapi-getlasterror
            if unsafe { GetLastError() } != ERROR_NO_MORE_FILES {
                size.partial = true;
            }
            break false;
        }
    };
    // SAFETY: closes the search opened above, once.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findclose
    let _ = unsafe { FindClose(handle) };
    stopped
}

/// One entry of `folder`: a file's size counts, a folder is walked later unless it is a link.
fn add(folder: &Path, d: &WIN32_FIND_DATAW, size: &mut FolderSize, todo: &mut Vec<PathBuf>) {
    let a = d.dwFileAttributes;
    if a & attrs::DIRECTORY == 0 {
        let bytes = (u64::from(d.nFileSizeHigh) << 32) | u64::from(d.nFileSizeLow);
        size.bytes = size.bytes.saturating_add(bytes);
        return;
    }
    if is_link(a, d.dwReserved0) {
        return;
    }
    let name = from_wide(&d.cFileName);
    if name != "." && name != ".." {
        todo.push(folder.join(name));
    }
}

/// Whether an entry of attributes `attrs` and reparse tag `tag` (`dwReserved0`, which holds
/// the tag when the reparse point attribute is set) stands for another place: a symbolic
/// link, a junction or a mount point (`IO_REPARSE_TAG_SYMLINK`, `IO_REPARSE_TAG_MOUNT_POINT`,
/// or any tag with the name surrogate bit). A cloud placeholder is not one.
fn is_link(attrs: u32, tag: u32) -> bool {
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
    const NAME_SURROGATE: u32 = 0x2000_0000;
    attrs & attrs::REPARSE_POINT != 0
        && (matches!(tag, IO_REPARSE_TAG_MOUNT_POINT | IO_REPARSE_TAG_SYMLINK)
            || tag & NAME_SURROGATE != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;
    use std::process::Command;

    /// A folder of its own under the temporary folder, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("hold-size-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a test folder");
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, bytes: usize) {
        std::fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    /// Runs `cmd /c <args>`; whether it worked.
    fn cmd(args: &[&std::ffi::OsStr]) -> bool {
        Command::new("cmd")
            .arg("/c")
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    }

    #[test]
    fn a_tree_of_three_levels_gives_its_sum_hidden_files_included() {
        let dir = TempDir::new("tree");
        let b = dir.0.join("a").join("b");
        let c = b.join("c");
        std::fs::create_dir_all(&c).unwrap();
        write(&dir.0.join("top.bin"), 1);
        write(&dir.0.join("a").join("un.bin"), 10);
        write(&b.join("deux.bin"), 200);
        write(&c.join("trois.bin"), 3000);
        // FILE_ATTRIBUTE_HIDDEN
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .attributes(2)
            .open(c.join("cache.bin"))
            .and_then(|mut f| std::io::Write::write_all(&mut f, &[0; 40_000]))
            .unwrap();
        std::fs::create_dir_all(dir.0.join("vide")).unwrap();
        assert_eq!(
            folder_size(&dir.0, &|| false),
            FolderSize {
                bytes: 43_211,
                partial: false
            }
        );
        assert_eq!(folder_size(&b, &|| false).bytes, 43_200);
    }

    #[test]
    fn a_link_is_not_followed() {
        let dir = TempDir::new("link");
        let outside = TempDir::new("link-target");
        write(&outside.0.join("gros.bin"), 50_000);
        write(&dir.0.join("petit.bin"), 5);
        let joined = dir.0.join("joint");
        let made = cmd(&[
            "mklink".as_ref(),
            "/J".as_ref(),
            joined.as_os_str(),
            outside.0.as_os_str(),
        ]);
        if !made {
            eprintln!("mklink /J did not run here: skipped");
            return;
        }
        let size = folder_size(&dir.0, &|| false);
        // the junction itself, asked for: not walked either
        let root = folder_size(&joined, &|| false);
        let _ = std::fs::remove_dir(&joined);
        assert_eq!(
            size,
            FolderSize {
                bytes: 5,
                partial: false
            }
        );
        assert_eq!(root, FolderSize::default());
    }

    #[test]
    fn only_links_are_skipped_cloud_placeholders_are_walked() {
        const REPARSE: u32 = attrs::DIRECTORY | attrs::REPARSE_POINT;
        // IO_REPARSE_TAG_SYMLINK, IO_REPARSE_TAG_MOUNT_POINT (junctions, mount points)
        assert!(is_link(REPARSE, 0xA000_000C));
        assert!(is_link(REPARSE, 0xA000_0003));
        // another name surrogate
        assert!(is_link(REPARSE, 0x2000_0099));
        // OneDrive's IO_REPARSE_TAG_CLOUD_6 and IO_REPARSE_TAG_CLOUD: their content is walked
        assert!(!is_link(REPARSE, 0x9000_601A));
        assert!(!is_link(REPARSE, 0x9000_001A));
        // a plain folder; a tag without the reparse attribute means nothing
        assert!(!is_link(attrs::DIRECTORY, 0));
        assert!(!is_link(attrs::DIRECTORY, 0xA000_000C));
    }

    #[test]
    fn a_denied_subfolder_gives_a_partial_size() {
        let dir = TempDir::new("denied");
        let shut = dir.0.join("ferme");
        std::fs::create_dir_all(&shut).unwrap();
        write(&shut.join("secret.bin"), 1_000);
        write(&dir.0.join("lisible.bin"), 7);
        // Everyone (S-1-1-0) denied listing the folder
        let denied = cmd(&[
            "icacls".as_ref(),
            shut.as_os_str(),
            "/deny".as_ref(),
            "*S-1-1-0:(RD)".as_ref(),
        ]);
        if !denied {
            eprintln!("icacls did not run here: skipped");
            return;
        }
        let size = folder_size(&dir.0, &|| false);
        let _ = cmd(&[
            "icacls".as_ref(),
            shut.as_os_str(),
            "/remove:d".as_ref(),
            "*S-1-1-0".as_ref(),
        ]);
        assert_eq!(
            size,
            FolderSize {
                bytes: 7,
                partial: true
            }
        );
    }

    #[test]
    fn a_walk_cancelled_stops_at_once() {
        let dir = TempDir::new("cancel");
        write(&dir.0.join("f.bin"), 9);
        assert!(folder_size(&dir.0, &|| true).partial);
    }

    #[test]
    fn a_folder_that_does_not_exist_is_partial() {
        let absent = std::env::temp_dir().join(format!("hold-size-absent-{}", std::process::id()));
        assert_eq!(
            folder_size(&absent, &|| false),
            FolderSize {
                bytes: 0,
                partial: true
            }
        );
    }
}
