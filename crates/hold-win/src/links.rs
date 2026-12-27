// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/shortcut.rs at 00303a5 (`create`), adapted for Hold.

//! Ctrl Maj F5 (lot 8): the four kinds of link, made without ever replacing what has the name,
//! and what Windows allows in a folder ([`facts`]). Nothing here writes to the registry or asks
//! for rights: developer mode is only read (decision 85).

use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use hold_core::links::{LinkFacts, LinkKind};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, GetVolumePathNameW, MOVE_FILE_FLAGS,
    MoveFileExW,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

use crate::shell::Apartment;
use crate::wide::{from_wide, long_path, verbatim, wide};

/// ERROR_PRIVILEGE_NOT_HELD: Windows refused a symbolic link to this account.
pub const PRIVILEGE_NOT_HELD: i32 = 1314;

/// Makes `link`, of `kind`, to `target`. What already has `link`'s name is never replaced: the
/// call fails (ERROR_ALREADY_EXISTS or ERROR_FILE_EXISTS).
pub fn create(kind: LinkKind, target: &Path, link: &Path) -> io::Result<()> {
    match kind {
        LinkKind::Shortcut => shortcut(target, link),
        LinkKind::Symbolic => {
            // (std asks with SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE: developer mode is
            // enough)
            let target = plain(target);
            match std::fs::metadata(verbatim(&target)).is_ok_and(|m| m.is_dir()) {
                true => std::os::windows::fs::symlink_dir(&target, verbatim(link)),
                false => std::os::windows::fs::symlink_file(&target, verbatim(link)),
            }
        }
        LinkKind::Junction => junction(target, link),
        LinkKind::Hard => std::fs::hard_link(verbatim(target), verbatim(link)),
    }
}

/// `target` without the `\\?\` that [`verbatim`] adds: what a link stores is read by people
/// and programs.
fn plain(target: &Path) -> PathBuf {
    let s = target.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => target.to_path_buf(),
    }
}

/// A `.lnk`. IPersistFile replaces what has the name, so it is saved under a name of its own,
/// reserved first by creating it, then moved to `link` without replacing.
fn shortcut(target: &Path, link: &Path) -> io::Result<()> {
    let dir = hold_core::path::parent(link).unwrap_or_default();
    let temp = reserve(&dir)?;
    let saved = save_shortcut(target, &temp).map_err(|e| io::Error::from_raw_os_error(win32(&e)));
    if let Err(e) = saved {
        let _ = std::fs::remove_file(verbatim(&temp));
        return Err(e);
    }
    let (from, to) = (long_path(&temp), long_path(link));
    // SAFETY: `from` and `to` are NUL-terminated UTF-16 that outlive the call; without
    // MOVEFILE_REPLACE_EXISTING, a name taken fails the call.
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw
    let moved = unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVE_FILE_FLAGS(0),
        )
    };
    moved.map_err(|e| {
        let _ = std::fs::remove_file(verbatim(&temp));
        io::Error::from_raw_os_error(win32(&e))
    })
}

/// The `<n>` of the next temporary shortcut name.
static TEMP_N: AtomicU64 = AtomicU64::new(0);

/// A `~hold-<pid>-<n>.lnk` in `dir` that did not exist, created empty so that the shortcut saved
/// over it and its removal on failure only ever touch Hold's own file.
fn reserve(dir: &Path) -> io::Result<PathBuf> {
    loop {
        let n = TEMP_N.fetch_add(1, Ordering::Relaxed);
        let temp = hold_core::path::join(dir, &format!("~hold-{}-{n}.lnk", std::process::id()));
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(verbatim(&temp));
        match made {
            Ok(_) => return Ok(temp),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

fn save_shortcut(target: &Path, at: &Path) -> windows::core::Result<()> {
    let _com = Apartment::enter();
    let target = plain(target);
    // SAFETY: COM is initialised on this thread while `_com` lives; every string is
    // NUL-terminated UTF-16 that outlives its call; the objects are released before `_com`.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nn-shobjidl_core-ishelllinkw
    // https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-ipersistfile-save
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let t = wide(&target);
        link.SetPath(PCWSTR(t.as_ptr()))?;
        let is_dir = std::fs::metadata(verbatim(&target)).is_ok_and(|m| m.is_dir());
        let dir = match is_dir {
            true => Some(target.clone()),
            false => hold_core::path::parent(&target),
        };
        if let Some(d) = dir.filter(|d| !d.as_os_str().is_empty()) {
            let dw = wide(&d);
            let _ = link.SetWorkingDirectory(PCWSTR(dw.as_ptr()));
        }
        let file: IPersistFile = link.cast()?;
        let l = wide(at);
        file.Save(PCWSTR(l.as_ptr()), true)?;
    }
    Ok(())
}

/// The Win32 code of an HRESULT made of one (`HRESULT_FROM_WIN32`), else the HRESULT itself.
fn win32(e: &windows::core::Error) -> i32 {
    let code = e.code().0;
    match (code as u32) & 0xFFFF_0000 {
        0x8007_0000 => code & 0xFFFF,
        _ => code,
    }
}

/// IO_REPARSE_TAG_MOUNT_POINT.
const MOUNT_POINT: u32 = 0xA000_0003;

/// A junction: a new empty folder made a mount point to `target`. When that fails, the folder is
/// taken back.
fn junction(target: &Path, link: &Path) -> io::Result<()> {
    std::fs::create_dir(verbatim(link))?;
    let made = mount_point(&plain(target), link);
    if made.is_err() {
        let _ = std::fs::remove_dir(verbatim(link));
    }
    made
}

fn mount_point(target: &Path, link: &Path) -> io::Result<()> {
    let folder = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(verbatim(link))?;
    let print: Vec<u16> = target.as_os_str().encode_wide_vec();
    let mut substitute: Vec<u16> = r"\??\".encode_utf16().collect();
    substitute.extend_from_slice(&print);
    let buffer = reparse_buffer(&substitute, &print)?;
    // SAFETY: `folder` is open for writing with FILE_FLAG_OPEN_REPARSE_POINT; `buffer` is a
    // REPARSE_DATA_BUFFER of the length given, which outlives the call; no output.
    // https://learn.microsoft.com/windows/win32/api/winioctl/ni-winioctl-fsctl_set_reparse_point
    unsafe {
        DeviceIoControl(
            HANDLE(folder.as_raw_handle()),
            FSCTL_SET_REPARSE_POINT,
            Some(buffer.as_ptr().cast()),
            buffer.len() as u32,
            None,
            0,
            None,
            None,
        )
    }
    .map_err(|e| io::Error::from_raw_os_error(win32(&e)))
}

/// A mount point's REPARSE_DATA_BUFFER: tag, length, reserved, then the two names' offsets and
/// lengths in bytes, then the names, each ended by a NUL that the lengths do not count.
fn reparse_buffer(substitute: &[u16], print: &[u16]) -> io::Result<Vec<u8>> {
    let too_long = || io::Error::from_raw_os_error(206); // ERROR_FILENAME_EXCED_RANGE
    let sub_bytes = u16::try_from(substitute.len() * 2).map_err(|_| too_long())?;
    let print_bytes = u16::try_from(print.len() * 2).map_err(|_| too_long())?;
    let names = (substitute.len() + 1 + print.len() + 1) * 2;
    let data = u16::try_from(8 + names).map_err(|_| too_long())?;
    let mut out = Vec::with_capacity(8 + usize::from(data));
    out.extend_from_slice(&MOUNT_POINT.to_le_bytes());
    out.extend_from_slice(&data.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&sub_bytes.to_le_bytes());
    out.extend_from_slice(&(sub_bytes + 2).to_le_bytes());
    out.extend_from_slice(&print_bytes.to_le_bytes());
    for c in substitute.iter().chain([&0]).chain(print).chain([&0]) {
        out.extend_from_slice(&c.to_le_bytes());
    }
    Ok(out)
}

trait EncodeWideVec {
    fn encode_wide_vec(&self) -> Vec<u16>;
}

impl EncodeWideVec for std::ffi::OsStr {
    fn encode_wide_vec(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}

/// The volume `path` is on (`E:\`, `\\nas\photos\`), `""` when Windows does not say.
pub(crate) fn volume_of(path: &Path) -> String {
    let w = wide(plain(path));
    let mut buf = [0u16; 1024];
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call; `buf` is writable, of the
    // length its slice gives.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumepathnamew
    match unsafe { GetVolumePathNameW(PCWSTR(w.as_ptr()), &mut buf) } {
        Ok(()) => from_wide(&buf),
        Err(_) => String::new(),
    }
}

/// Developer mode, read (never written) in the machine's registry.
const DEV_MODE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock";

/// Whether Windows lets this account make symbolic links: developer mode, or an elevated token
/// (decision 85).
pub fn symlinks_allowed() -> bool {
    use windows::Win32::Security::TokenElevationTypeFull;
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let dev = crate::drives::registry_dword(
        HKEY_LOCAL_MACHINE,
        DEV_MODE,
        "AllowDevelopmentWithoutDevLicense",
    );
    dev == Some(1) || crate::desktop::elevation() == Some(TokenElevationTypeFull)
}

/// What Windows allows for links to `sources` in `dest`; `names`: the names they may take
/// ([`hold_core::links::candidates`]), of which those already in `dest` are told.
pub fn facts(sources: &[PathBuf], dest: &Path, names: &[String]) -> LinkFacts {
    let dest_volume = volume_of(dest);
    let dest_ntfs = (!dest_volume.is_empty())
        && crate::idle::volume_facts(Path::new(&dest_volume))
            .is_some_and(|f| f.fs.eq_ignore_ascii_case("NTFS"));
    let taken = (names.iter())
        .filter(|n| std::fs::symlink_metadata(verbatim(&hold_core::path::join(dest, n))).is_ok())
        .map(|n| n.to_lowercase())
        .collect();
    LinkFacts {
        dest_ntfs,
        symlinks: symlinks_allowed(),
        volumes: sources.iter().map(|s| volume_of(s)).collect(),
        dest_volume,
        taken,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, under the temporary folder, named `hold-*`.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hold-links-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_shortcut_never_replaces() {
        let dir = scratch("lnk");
        let target = dir.join("budget-2027.xlsx");
        std::fs::write(&target, b"x").unwrap();
        let link = dir.join("budget-2027 - Raccourci.lnk");
        create(LinkKind::Shortcut, &target, &link).unwrap();
        assert!(link.exists());
        let first = std::fs::read(&link).unwrap();
        // the name is taken: it fails, and the link is as it was
        let other = dir.join("autre.txt");
        std::fs::write(&other, b"y").unwrap();
        let again = create(LinkKind::Shortcut, &other, &link).unwrap_err();
        assert!(matches!(again.raw_os_error(), Some(80 | 183)), "{again:?}");
        assert_eq!(std::fs::read(&link).unwrap(), first);
        // nothing left behind
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("~hold-"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file that already has a name Hold would save under is skipped, and left as it was,
    /// whether the shortcut is made or fails.
    #[test]
    fn a_shortcut_never_touches_a_file_named_like_its_temporary() {
        let dir = scratch("lnk-temp");
        let pid = std::process::id();
        // from the next name Hold would take, whatever the other tests have taken before; 200
        // leaves room for the ones running alongside
        let from = TEMP_N.load(Ordering::Relaxed);
        let theirs: Vec<PathBuf> = (from..from + 200)
            .map(|n| dir.join(format!("~hold-{pid}-{n}.lnk")))
            .collect();
        for (n, p) in theirs.iter().enumerate() {
            std::fs::write(p, format!("à eux {n}")).unwrap();
        }
        let target = dir.join("a.txt");
        std::fs::write(&target, b"a").unwrap();
        let link = dir.join("a.lnk");
        create(LinkKind::Shortcut, &target, &link).unwrap();
        // every name of theirs was met and skipped
        assert!(TEMP_N.load(Ordering::Relaxed) > from + 200);
        // the name is taken: it fails, and still leaves their files
        assert!(create(LinkKind::Shortcut, &target, &link).is_err());
        for (n, p) in theirs.iter().enumerate() {
            assert_eq!(std::fs::read_to_string(p).unwrap(), format!("à eux {n}"));
        }
        let hold_left = std::fs::read_dir(&dir).unwrap().count() - theirs.len() - 2;
        assert_eq!(hold_left, 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_junction_and_a_hard_link() {
        let dir = scratch("junction");
        let target = dir.join("Photos");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("a.jpg"), b"a").unwrap();
        let link = dir.join("Photos lien");
        create(LinkKind::Junction, &target, &link).unwrap();
        let meta = std::fs::symlink_metadata(&link).unwrap();
        assert!(meta.file_type().is_symlink() || meta.is_dir());
        assert_eq!(std::fs::read(link.join("a.jpg")).unwrap(), b"a");
        // the name is taken: it fails, and the folder that was there stays
        assert!(create(LinkKind::Junction, &target, &link).is_err());
        assert!(link.join("a.jpg").exists());
        // a hard link: the same file under a second name
        let file = dir.join("a.txt");
        std::fs::write(&file, b"un").unwrap();
        let second = dir.join("b.txt");
        create(LinkKind::Hard, &file, &second).unwrap();
        std::fs::write(&file, b"deux").unwrap();
        assert_eq!(std::fs::read(&second).unwrap(), b"deux");
        assert!(create(LinkKind::Hard, &file, &second).is_err());
        // removing the junction leaves its target
        std::fs::remove_dir(&link).unwrap();
        assert!(target.join("a.jpg").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A symbolic link, when Windows allows it to this account; else Windows' refusal is the
    /// one the window words (decision 85).
    #[test]
    fn a_symbolic_link_or_the_refusal() {
        let dir = scratch("symlink");
        let target = dir.join("a.txt");
        std::fs::write(&target, b"a").unwrap();
        let link = dir.join("a lien.txt");
        match create(LinkKind::Symbolic, &target, &link) {
            Ok(()) => {
                eprintln!("symbolic link: made");
                assert!(
                    std::fs::symlink_metadata(&link)
                        .unwrap()
                        .file_type()
                        .is_symlink()
                );
                assert_eq!(std::fs::read(&link).unwrap(), b"a");
                assert!(create(LinkKind::Symbolic, &target, &link).is_err());
            }
            Err(e) => {
                eprintln!("symbolic link: refused by Windows (1314)");
                assert_eq!(e.raw_os_error(), Some(PRIVILEGE_NOT_HELD), "{e:?}");
                assert!(!symlinks_allowed());
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_windows_allows_in_a_folder() {
        let dir = scratch("facts");
        let file = dir.join("budget-2027.xlsx");
        std::fs::write(&file, b"x").unwrap();
        std::fs::write(dir.join("budget-2027 - Raccourci.lnk"), b"").unwrap();
        let names = [
            "budget-2027 - raccourci.lnk".to_string(),
            "absent.txt".into(),
        ];
        let f = facts(std::slice::from_ref(&file), &dir, &names);
        assert_eq!(f.taken, ["budget-2027 - raccourci.lnk"]);
        assert!(!f.dest_volume.is_empty());
        assert_eq!(f.volumes, std::slice::from_ref(&f.dest_volume));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_reparse_buffer() {
        let sub: Vec<u16> = r"\??\C:\x".encode_utf16().collect();
        let print: Vec<u16> = r"C:\x".encode_utf16().collect();
        let b = reparse_buffer(&sub, &print).unwrap();
        assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), MOUNT_POINT);
        let data = u16::from_le_bytes([b[4], b[5]]);
        assert_eq!(usize::from(data) + 8, b.len());
        // substitute at 0, 16 bytes; print after its NUL, 8 bytes
        assert_eq!(u16::from_le_bytes([b[8], b[9]]), 0);
        assert_eq!(u16::from_le_bytes([b[10], b[11]]), 16);
        assert_eq!(u16::from_le_bytes([b[12], b[13]]), 18);
        assert_eq!(u16::from_le_bytes([b[14], b[15]]), 8);
    }
}
