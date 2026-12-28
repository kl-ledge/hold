//! The old files Hold kept on SFTP and FTP servers (PR 8b3, decision 14): a replacement there
//! puts the old one aside under a hidden name (`.<nom>.hold-<copie>-ancien`), and never deletes
//! it alone. Hold keeps their list itself (`anciens.json`, beside `settings.json`), without
//! asking the servers, for Paramètres › « Anciens fichiers gardés ». Only the saved
//! connections' are written: a connection of a day is gone at the next launch.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::remote::ConnectionId;

/// An old file kept on a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptOld {
    /// Its server's connection.
    pub connection: ConnectionId,
    /// Its path on the server: `/etc/nginx/.nginx.conf.hold-3f9a-ancien`.
    pub path: String,
    /// The file it was before the replacement: `/etc/nginx/nginx.conf`.
    pub replaced: String,
    /// When it was put aside, in ms since 1970.
    pub at: u64,
}

impl KeptOld {
    /// The old file `path` (`/etc/.nginx.conf.hold-3f9a-ancien`) on `connection`, put aside at
    /// `at`; `None` when its name is not one Hold gives.
    pub fn aside(connection: ConnectionId, path: &str, at: u64) -> Option<Self> {
        let (dir, name) = path.rsplit_once('/')?;
        let hidden = name.strip_prefix('.')?.strip_suffix("-ancien")?;
        let (original, _copy) = hidden.rsplit_once(".hold-")?;
        (!original.is_empty()).then(|| Self {
            connection,
            path: path.to_string(),
            replaced: format!("{dir}/{original}"),
            at,
        })
    }

    /// Its name on the server: `.nginx.conf.hold-3f9a-ancien`.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// Its number for the intents, the same from one launch to the next:
    /// `c1:/etc/nginx/.nginx.conf.hold-3f9a-ancien`.
    pub fn id(&self) -> String {
        format!("{}:{}", self.connection, self.path)
    }
}

/// The list, and a number that changes with it, for the writer.
#[derive(Debug, Clone, Default)]
pub struct KeptOlds {
    list: Vec<KeptOld>,
    revision: u64,
    /// The file was there but could not be read, nor set aside: this launch must not write
    /// over it (the list it holds would be lost).
    pub unwritable: bool,
}

impl KeptOlds {
    /// The old files, in the order they were kept.
    pub fn list(&self) -> &[KeptOld] {
        &self.list
    }

    /// Changes each time the list does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Adds `old`, unless it is there already.
    pub fn add(&mut self, old: KeptOld) {
        if !self
            .list
            .iter()
            .any(|o| o.connection == old.connection && o.path == old.path)
        {
            self.list.push(old);
            self.revision += 1;
        }
    }

    /// Takes away the one whose number is `id`; `false` if none is.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.list.len();
        self.list.retain(|o| o.id() != id);
        let gone = self.list.len() != before;
        if gone {
            self.revision += 1;
        }
        gone
    }

    /// The one whose number is `id`.
    pub fn find(&self, id: &str) -> Option<&KeptOld> {
        self.list.iter().find(|o| o.id() == id)
    }

    /// What `anciens.json` holds: the saved connections' only.
    pub fn to_json(&self) -> Vec<u8> {
        let items = (self.list.iter())
            .filter(|o| o.connection.is_saved())
            .map(|o| Item {
                connection: o.connection.to_string(),
                path: o.path.clone(),
                replaced: o.replaced.clone(),
                at: o.at,
            })
            .collect();
        serde_json::to_vec_pretty(&File { version: 1, items }).unwrap_or_default()
    }

    /// The list `bytes` hold; `None` when they do not read. An item whose connection does not
    /// read is left out.
    pub fn from_json(bytes: &[u8]) -> Option<Self> {
        let file: File = serde_json::from_slice(bytes).ok()?;
        let list = (file.items.into_iter())
            .filter_map(|i| {
                Some(KeptOld {
                    connection: ConnectionId::parse(&i.connection)?,
                    path: i.path,
                    replaced: i.replaced,
                    at: i.at,
                })
            })
            .collect();
        Some(Self {
            list,
            revision: 0,
            unwritable: false,
        })
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Serialize, Deserialize)]
struct Item {
    connection: String,
    path: String,
    replaced: String,
    at: u64,
}

/// Reads the list at `path`: empty when there is no file; a damaged or unreadable file is set
/// aside beside it (`<name>.bad-<secs>`), never written over, and the list starts empty; one
/// that cannot be set aside either is not written this launch ([`KeptOlds::unwritable`]). The
/// note says what happened, for the log.
pub fn load(path: &Path) -> (KeptOlds, Option<String>) {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return (KeptOlds::default(), None),
        Err(e) => {
            return match set_aside(path) {
                Ok(backup) => (
                    KeptOlds::default(),
                    Some(format!(
                        "anciens: unreadable ({e}), moved to {}",
                        backup.display()
                    )),
                ),
                Err(moved) => (
                    KeptOlds {
                        unwritable: true,
                        ..KeptOlds::default()
                    },
                    Some(format!(
                        "anciens: unreadable ({e}) and could not be moved aside ({moved}): not written this launch"
                    )),
                ),
            };
        }
    };
    if let Some(list) = KeptOlds::from_json(&bytes) {
        return (list, None);
    }
    let note = match set_aside(path) {
        Ok(backup) => format!("anciens: damaged, moved to {}", backup.display()),
        Err(e) => format!("anciens: damaged and could not be moved aside: {e}"),
    };
    (KeptOlds::default(), Some(note))
}

/// Writes `json` ([`KeptOlds::to_json`]) to `path` through a temporary file.
///
/// # Errors
///
/// When the folder, the temporary file or the rename fails.
pub fn save(path: &Path, json: &[u8]) -> io::Result<()> {
    crate::settings::write_atomic(path, json)
}

/// Moves `path` to `<name>.bad-<secs>` beside it (another number if taken).
fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".bad-{}", crate::sizes_cache::now_secs()));
    let base = PathBuf::from(name);
    let mut backup = base.clone();
    let mut n = 1;
    while backup.exists() {
        let mut name = base.as_os_str().to_owned();
        name.push(format!("-{n}"));
        backup = PathBuf::from(name);
        n += 1;
    }
    std::fs::rename(path, &backup)?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    const C1: ConnectionId = ConnectionId::Saved(1);

    #[test]
    fn an_old_file_s_name_says_what_it_replaced() {
        let old = KeptOld::aside(C1, "/etc/nginx/.nginx.conf.hold-3f9a-ancien", 5).unwrap();
        assert_eq!(old.replaced, "/etc/nginx/nginx.conf");
        assert_eq!(old.name(), ".nginx.conf.hold-3f9a-ancien");
        assert_eq!(old.id(), "c1:/etc/nginx/.nginx.conf.hold-3f9a-ancien");
        let root = KeptOld::aside(C1, "/.a.hold-1-ancien", 5).unwrap();
        assert_eq!(root.replaced, "/a");
        for not in ["/etc/nginx.conf", "/etc/.x.hold-1", "/etc/.hold-1-ancien"] {
            assert_eq!(KeptOld::aside(C1, not, 5), None, "{not}");
        }
    }

    #[test]
    fn the_list_keeps_the_saved_connections_from_one_launch_to_the_next() {
        let mut list = KeptOlds::default();
        let old = KeptOld::aside(C1, "/etc/.a.hold-1-ancien", 7).unwrap();
        list.add(old.clone());
        list.add(old.clone());
        list.add(KeptOld::aside(ConnectionId::Typed(1), "/.b.hold-2-ancien", 8).unwrap());
        assert_eq!((list.list().len(), list.revision()), (2, 2));
        let back = KeptOlds::from_json(&list.to_json()).unwrap();
        assert_eq!(back.list(), std::slice::from_ref(&old));
        assert!(list.remove(&old.id()));
        assert!(!list.remove(&old.id()));
        assert_eq!(list.revision(), 3);
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_the_list_starts_empty() {
        let dir = std::env::temp_dir().join(format!("hold-anciens-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("anciens.json");
        assert!(load(&path).0.list().is_empty());
        std::fs::write(&path, b"{ pas du json").unwrap();
        let (list, note) = load(&path);
        assert!(list.list().is_empty());
        assert!(note.unwrap().starts_with("anciens: damaged, moved to"));
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file there but unreadable is set aside, never written over (review m3): here a folder
    /// in its place, which cannot be read as a file.
    #[test]
    fn an_unreadable_list_is_set_aside() {
        let dir =
            std::env::temp_dir().join(format!("hold-anciens-unreadable-{}", std::process::id()));
        let path = dir.join("anciens.json");
        std::fs::create_dir_all(path.join("x")).unwrap();
        let (list, note) = load(&path);
        assert!(list.list().is_empty() && !list.unwritable);
        assert!(note.unwrap().contains("unreadable"));
        assert!(!path.exists(), "moved aside");
        let aside: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(aside.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
