//! Why a folder could not be listed. Kept here, beside the model, so that the state can
//! turn it into the French alert and the listing service can carry it without Windows;
//! `hold-win` gives it from the system's error codes. And what changed in a watched folder,
//! with how a listing takes it ([`apply_changes`]).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::archive::ArchiveFault;
use crate::entry::{Entry, Filter};
use crate::sort::SortSpec;

/// Why listing a folder stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListError {
    /// The folder does not exist, or no longer.
    NotFound,
    /// Windows refused to list it.
    AccessDenied,
    /// The server refused the Windows account, or knows none: another one is asked for.
    Account,
    /// A name Windows does not accept as a folder.
    InvalidName,
    /// The path is a file's: the state opens its folder with the cursor on it.
    NotADirectory,
    /// A drive that is not ready.
    NotReady,
    /// A removable or optical drive with nothing in it.
    NoMedia,
    /// A network path Windows could not reach.
    NetworkPath,
    /// The share's server did not answer the quick question asked before listing.
    ServerSilent,
    /// The path is an archive, or in one, that could not be read.
    Archive(ArchiveFault),
    /// Another system error, by its code.
    Os(u32),
    /// The listing was abandoned (another folder was asked for).
    Cancelled,
}

/// A tab, as the listing service and the state name it. Stays the same while the tab lives,
/// whatever its place in the tab bar.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct TabId(pub u64);

/// What a folder weighs, its subfolders included, as the size service found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FolderSize {
    /// The bytes of every file found.
    pub bytes: u64,
    /// Some subfolder could not be read: the folder weighs at least `bytes`.
    pub partial: bool,
}

/// More names than this changed in one packet of a watched folder: the folder is listed
/// again, as Ctrl R does, instead of reading each name.
pub const MAX_CHANGED_NAMES: usize = 256;

/// The step of a listing on an SMB server while the server is asked whether it answers.
pub const STEP_PROBE: &str = "Sonde du serveur";
/// The step of a listing on an SMB server while it gives its shares.
pub const STEP_SHARES: &str = "Lecture des partages";
/// The step of a listing on an SMB server while the account window is open.
pub const STEP_ACCOUNT: &str = "Windows demande des identifiants";

/// A name of a watched folder, read again after a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// The name as the watch reported it.
    pub name: Arc<str>,
    /// The entry of that name now, as the listing reads it (the disk's spelling); `None`
    /// when there is none any more.
    pub entry: Option<Entry>,
}

/// What changed in a watched folder during one packet of changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changes {
    /// The names changed, read again.
    Names {
        /// Each name, as it is now.
        changed: Vec<Changed>,
        /// Names renamed by another program, from the old to the new: the new entry keeps
        /// the old one's mark.
        renamed: Vec<(Arc<str>, Arc<str>)>,
    },
    /// The names cannot be told (too many, events lost, the folder itself changed): the
    /// folder is to be listed again.
    Rescan,
}

/// A listing with changes applied: see [`apply_changes`].
#[derive(Debug, Clone)]
pub struct Applied {
    /// Every entry: those kept, at their place, then those added.
    pub entries: Arc<[Entry]>,
    /// The entries the filter shows, sorted.
    pub order: Arc<[u32]>,
    /// By index in the old entries, its index in the new ones; `None` for an entry gone.
    pub moved: Vec<Option<u32>>,
}

/// A name as Windows compares names: without case.
fn fold_case(name: &str) -> String {
    name.to_lowercase()
}

/// Applies `changed` to a listing (`entries`, and `order`, sorted by `sort`, of those
/// `filter` shows): an entry changed is replaced, one gone removed, one new added after the
/// others; the order keeps every other entry where it stands and puts the new and changed
/// ones at their sorted place, without sorting again. Names are matched without case, as
/// Windows does. `folder_size` gives the size known of a folder, for a sort by size.
/// `None` when nothing changes.
pub fn apply_changes(
    entries: &[Entry],
    order: &[u32],
    changed: &[Changed],
    sort: SortSpec,
    filter: &Filter,
    folder_size: &dyn Fn(&Entry) -> Option<u64>,
) -> Option<Applied> {
    // the last news of each name; in the order the names came, for the entries added
    let mut news: HashMap<String, Option<&Entry>> = HashMap::new();
    let mut came: Vec<String> = Vec::new();
    let mut lengths: HashSet<usize> = HashSet::new();
    for c in changed {
        let key = fold_case(&c.name);
        lengths.insert(c.name.len());
        if let Some(e) = &c.entry {
            lengths.insert(e.name.len());
        }
        if news.insert(key.clone(), c.entry.as_ref()).is_none() {
            came.push(key);
        }
    }
    let mut used: HashSet<String> = HashSet::new();
    let mut kept: Vec<Entry> = Vec::with_capacity(entries.len() + changed.len());
    let mut moved: Vec<Option<u32>> = Vec::with_capacity(entries.len());
    // the new indices of the entries changed or added: placed again in the order
    let mut place: Vec<u32> = Vec::new();
    let mut any = false;
    for e in entries {
        // (most names are not among the changed: their length tells, without folding them)
        let news_of = if lengths.contains(&e.name.len()) {
            let key = fold_case(&e.name);
            news.get(&key).map(|n| (key, *n))
        } else {
            None
        };
        match news_of {
            None => {
                moved.push(Some(kept.len() as u32));
                kept.push(e.clone());
            }
            Some((key, None)) => {
                used.insert(key);
                moved.push(None);
                any = true;
            }
            Some((key, Some(now))) => {
                used.insert(key);
                let at = kept.len() as u32;
                moved.push(Some(at));
                if now != e {
                    any = true;
                    place.push(at);
                }
                kept.push(now.clone());
            }
        }
    }
    for key in came {
        if used.contains(&key) {
            continue;
        }
        if let Some(Some(now)) = news.get(&key) {
            place.push(kept.len() as u32);
            kept.push((*now).clone());
            any = true;
        }
    }
    if !any {
        return None;
    }
    let again: HashSet<u32> = place.iter().copied().collect();
    let mut new_order: Vec<u32> = order
        .iter()
        .filter_map(|&i| moved.get(i as usize).copied().flatten())
        .filter(|i| !again.contains(i))
        .collect();
    for i in place {
        if !filter.accepts(&kept[i as usize]) {
            continue;
        }
        let at = new_order
            .partition_point(|&j| sort.compare_at(&kept, j, i, folder_size) == Ordering::Less);
        new_order.insert(at, i);
    }
    Some(Applied {
        entries: kept.into(),
        order: new_order.into(),
        moved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{EntryKind, attrs};
    use crate::sort::SortKey;

    fn file(name: &str, size: u64) -> Entry {
        Entry::new(name, EntryKind::File, size, 0, 0)
    }

    fn now(name: &str, entry: Option<Entry>) -> Changed {
        Changed {
            name: name.into(),
            entry,
        }
    }

    fn sorted(entries: &[Entry], sort: SortSpec) -> Vec<u32> {
        let mut order: Vec<u32> = (0..entries.len() as u32).collect();
        sort.sort_indices(entries, &mut order);
        order
    }

    fn shown(applied: &Applied) -> Vec<String> {
        applied
            .order
            .iter()
            .map(|&i| applied.entries[i as usize].name.to_string())
            .collect()
    }

    #[test]
    fn entries_are_added_changed_and_removed_in_place() {
        let entries = vec![
            Entry::new("sous", EntryKind::Dir, 0, 0, 0),
            file("b.txt", 1),
            file("d.txt", 1),
        ];
        let sort = SortSpec::default();
        let order = sorted(&entries, sort);
        let applied = apply_changes(
            &entries,
            &order,
            &[
                now("c.txt", Some(file("c.txt", 3))),
                now("B.TXT", Some(file("b.txt", 2))),
                now("d.txt", None),
                now("a.txt", Some(file("a.txt", 1))),
            ],
            sort,
            &Filter::default(),
            &|_| None,
        )
        .expect("changed");
        assert_eq!(shown(&applied), ["sous", "a.txt", "b.txt", "c.txt"]);
        assert_eq!(applied.moved, [Some(0), Some(1), None]);
        assert_eq!(applied.entries[1].size, 2);
        // the same news again: nothing to do
        let order: Vec<u32> = applied.order.to_vec();
        assert!(
            apply_changes(
                &applied.entries,
                &order,
                &[now("c.txt", Some(file("c.txt", 3))), now("zz", None)],
                sort,
                &Filter::default(),
                &|_| None,
            )
            .is_none()
        );
    }

    #[test]
    fn a_name_changing_case_stays_one_entry() {
        let entries = vec![file("a.txt", 1)];
        let sort = SortSpec::default();
        let applied = apply_changes(
            &entries,
            &[0],
            &[
                now("a.txt", Some(file("A.txt", 1))),
                now("A.txt", Some(file("A.txt", 1))),
            ],
            sort,
            &Filter::default(),
            &|_| None,
        )
        .expect("changed");
        assert_eq!(shown(&applied), ["A.txt"]);
    }

    #[test]
    fn an_entry_changed_moves_to_its_sorted_place_and_the_filter_holds() {
        let entries = vec![file("a", 10), file("b", 20), file("c", 30)];
        let sort = SortSpec::default().with_key(SortKey::Size);
        let order = sorted(&entries, sort);
        assert_eq!(order, [2, 1, 0], "biggest first");
        let applied = apply_changes(
            &entries,
            &order,
            &[
                now("a", Some(file("a", 40))),
                now(
                    "h",
                    Some(Entry::new("h", EntryKind::File, 99, 0, attrs::HIDDEN)),
                ),
            ],
            sort,
            &Filter::default(),
            &|_| None,
        )
        .expect("changed");
        assert_eq!(
            shown(&applied),
            ["a", "c", "b"],
            "the hidden one is not shown"
        );
        assert_eq!(applied.entries.len(), 4, "but it is kept");
    }

    #[test]
    fn unsorted_puts_new_entries_last_of_their_kind() {
        let entries = vec![file("z", 1), file("a", 1)];
        let sort = SortSpec::default().with_key(SortKey::Unsorted);
        let applied = apply_changes(
            &entries,
            &[0, 1],
            &[
                now("m", Some(file("m", 1))),
                now("d", Some(Entry::new("d", EntryKind::Dir, 0, 0, 0))),
            ],
            sort,
            &Filter::default(),
            &|_| None,
        )
        .expect("changed");
        assert_eq!(shown(&applied), ["d", "z", "a", "m"]);
    }
}
