//! A few names of a folder read again, as the listing reads them: what the watch service
//! does with the names a change notification gave ([`crate::watch`]).

use std::path::Path;
use std::sync::Arc;

use hold_core::listing::{Changed, ListError};

use crate::listing::stat_entry;

/// Each of `names` in `dir`, as [`crate::listing::list_dir`] would list it (the disk's
/// spelling, the same fields), or `None` for a name there is no entry of any more; in the
/// order of `names`.
///
/// # Errors
///
/// When a name cannot be told (the folder itself gone, access refused): the folder is then to
/// be listed again.
pub fn stat_names(dir: &Path, names: &[Arc<str>]) -> Result<Vec<Changed>, ListError> {
    names
        .iter()
        .map(|name| match stat_entry(dir, name) {
            Ok(entry) => Ok(Changed {
                name: name.clone(),
                entry,
            }),
            Err(e) => Err(e),
        })
        .collect()
}
