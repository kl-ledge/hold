//! The recent folders of the sidebar (`recentFolders` in `settings.json`): the folders of
//! the disk the tabs arrived in, the most recent first, without repeats. Data, not a
//! setting: neither Annuler nor « Rétablir cette rubrique » touch them.

use std::path::Path;

use crate::path;
use crate::settings::RECENT_FOLDERS;

/// `dir` first in `list`: the same folder written otherwise goes, and the list keeps
/// [`RECENT_FOLDERS`] at most. Returns whether `list` changed.
pub fn note(list: &mut Vec<String>, dir: &Path) -> bool {
    let text = dir.to_string_lossy();
    if list.first().is_some_and(|first| *first == text) {
        return false;
    }
    list.retain(|p| !path::same(Path::new(p), dir));
    list.insert(0, text.into_owned());
    list.truncate(RECENT_FOLDERS);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_goes_first_once() {
        let mut list = vec![r"E:\y".to_string(), r"D:\x".to_string()];
        assert!(note(&mut list, Path::new(r"d:\X")));
        assert_eq!(list, [r"d:\X", r"E:\y"]);
        assert!(!note(&mut list, Path::new(r"d:\X")));
    }
}
