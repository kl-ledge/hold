//! Windows' own folders for the sidebar (Bureau, Documents, Téléchargements, Images, Musique,
//! Vidéos): where they are now, OneDrive or a moved folder included. Only read: nothing is
//! made, nothing written to the registry or the shell.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_Videos, FOLDERID_Windows,
    KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::GUID;

pub use hold_core::drive::KnownFolder;
use hold_core::settings::FolderId;

fn guid(id: FolderId) -> &'static GUID {
    match id {
        FolderId::Desktop => &FOLDERID_Desktop,
        FolderId::Documents => &FOLDERID_Documents,
        FolderId::Downloads => &FOLDERID_Downloads,
        FolderId::Pictures => &FOLDERID_Pictures,
        FolderId::Music => &FOLDERID_Music,
        FolderId::Videos => &FOLDERID_Videos,
    }
}

/// Where `id` is now; `None` when Windows does not say (no such folder for this account,
/// or a folder redirected somewhere gone).
pub fn path(id: FolderId) -> Option<PathBuf> {
    known(guid(id))
}

/// The folders of Windows and of the programs, where Windows put them (`Windows`,
/// `ProgramFiles`, `ProgramFilesX86`): les doublons show their copies but never mark them
/// (lot 8, PR 20, decision 178). No path is written anywhere; one Windows does not give is
/// left out.
pub fn system_folders() -> Vec<PathBuf> {
    [
        &FOLDERID_Windows,
        &FOLDERID_ProgramFiles,
        &FOLDERID_ProgramFilesX86,
    ]
    .into_iter()
    .filter_map(known)
    .collect()
}

/// Where the known folder `id` is now.
fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: the GUID is one of Windows' constants, alive for the call. KF_FLAG_DEFAULT
    // never makes the folder (no KF_FLAG_CREATE). On success the string Windows gives is
    // read, copied, then freed with CoTaskMemFree as the documentation asks; on failure the
    // wrapper gives no pointer (Windows sets it to NULL), so there is nothing to free.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shgetknownfolderpath
    // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-cotaskmemfree
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = (!p.is_null()).then(|| PathBuf::from(OsString::from_wide(p.as_wide())));
        CoTaskMemFree(Some(p.0 as *const _));
        path.filter(|p| !p.as_os_str().is_empty())
    }
}

/// The folders Windows gives, in the spec's order; one it does not give is left out.
pub fn known_folders() -> Vec<KnownFolder> {
    FolderId::ALL
        .into_iter()
        .filter_map(|id| path(id).map(|path| KnownFolder { id, path }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documents_folder_is_found_and_absolute() {
        let docs = path(FolderId::Documents).expect("Documents");
        assert!(docs.is_absolute(), "{docs:?}");
        assert!(docs.is_dir(), "{docs:?}");
    }

    #[test]
    fn the_folders_come_in_the_spec_s_order() {
        let ids: Vec<FolderId> = known_folders().iter().map(|f| f.id).collect();
        let order: Vec<FolderId> = FolderId::ALL
            .into_iter()
            .filter(|id| ids.contains(id))
            .collect();
        assert_eq!(ids, order);
    }

    #[test]
    fn the_folders_of_windows_and_the_programs_are_where_windows_says() {
        let roots = system_folders();
        assert_eq!(roots.len(), 3, "{roots:?}");
        for r in &roots {
            assert!(r.is_absolute() && r.is_dir(), "{r:?}");
        }
        assert!(roots[0].join("System32").is_dir(), "{roots:?}");
    }
}
