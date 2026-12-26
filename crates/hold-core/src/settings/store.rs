// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth crates/berth-core/src/settings/store.rs and crates/berth-core/src/fs.rs at
// fde6d58, adapted for Hold.

//! Reading and writing the settings file. `load` never modifies a readable file except to
//! move a corrupt one aside; `save` is atomic.
//!
//! Disk access: call these on a worker thread, never on the window's thread nor under the
//! state's lock.

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::document::merged;
use super::migrate::migrate;
use super::schema::{SETTINGS_VERSION, Settings, SettingsError, lenient_notes};

/// What `load` found on disk.
///
/// `Recovered` and `Newer` carry no settings: the caller decides what to run with
/// (normally [`Settings::default`]) and whether to save.
#[derive(Debug)]
pub enum LoadOutcome {
    /// A valid file, migrated and clamped, and a note for each setting written by hand that
    /// could not be read as written and took its default ([`lenient_notes`]). Boxed: the
    /// settings outweigh the other variants.
    Loaded(Box<Settings>, Vec<String>),
    /// No file exists yet.
    FirstRun,
    /// The file was unreadable as settings and has been renamed to `backup`; the original
    /// name no longer exists.
    Recovered {
        /// Where the corrupt file now lives.
        backup: PathBuf,
    },
    /// The file was written by a newer Hold and is left untouched.
    Newer {
        /// Schema version found in the file.
        found: u32,
    },
}

/// Loads settings from `path`.
///
/// # Errors
///
/// [`SettingsError::Io`] when the file cannot be read or a corrupt file cannot be moved
/// aside. Content problems are not errors: they yield `Recovered`.
pub fn load(path: &Path) -> Result<LoadOutcome, SettingsError> {
    let text = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(LoadOutcome::FirstRun),
        Err(e) => return Err(e.into()),
    };
    match read(&text) {
        Ok(r) => Ok(LoadOutcome::Loaded(Box::new(r.settings), r.notes)),
        Err(Unreadable::Newer { found }) => Ok(LoadOutcome::Newer { found }),
        Err(Unreadable::Io(e)) => Err(SettingsError::Io(e)),
        Err(Unreadable::Content(_)) => recover(path),
    }
}

/// A settings file read: the document as written, the settings it gives, and the notes
/// of [`lenient_notes`].
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    /// The JSON as written, keys in their order: what [`save_merged`] writes over.
    pub document: serde_json::Value,
    /// The settings, migrated and clamped.
    pub settings: Settings,
    /// A note for each setting written by hand that took its default.
    pub notes: Vec<String>,
}

/// Why a settings file could not be read.
#[derive(Debug)]
pub enum Unreadable {
    /// Not JSON, an unreadable version or a strictly typed field of the wrong type; the
    /// text says what.
    Content(String),
    /// Written by a newer Hold.
    Newer {
        /// Schema version found in the file.
        found: u32,
    },
    /// The migration hit the disk and failed.
    Io(io::Error),
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Content(why) => f.write_str(why),
            Self::Io(e) => write!(f, "{e}"),
            Self::Newer { found } => write!(f, "version {found} is a newer Hold's"),
        }
    }
}

/// Reads the bytes of a settings file, with no effect on the disk: [`load`] at launch, and
/// the file read again when it changes while Hold runs (lot 6).
///
/// # Errors
///
/// [`Unreadable`] when the bytes are not settings this Hold reads.
pub fn read(bytes: &[u8]) -> Result<Read, Unreadable> {
    let document = serde_json::from_slice::<serde_json::Value>(bytes)
        .map_err(|e| Unreadable::Content(e.to_string()))?;
    let version = match document.get("version") {
        None => SETTINGS_VERSION,
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| Unreadable::Content(format!("version {v} is not a number")))?,
    };
    if version > SETTINGS_VERSION {
        return Err(Unreadable::Newer { found: version });
    }
    let notes = lenient_notes(&document);
    match migrate(document.clone(), version) {
        Ok(settings) => Ok(Read {
            document,
            settings,
            notes,
        }),
        Err(SettingsError::Io(e)) => Err(Unreadable::Io(e)),
        Err(e) => Err(Unreadable::Content(e.to_string())),
    }
}

/// Moves the unreadable file to `<name>.bad-<unix seconds>` beside it.
fn recover(path: &Path) -> Result<LoadOutcome, SettingsError> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let base = sibling(path, &format!(".bad-{secs}"));
    let mut backup = base.clone();
    let mut n = 1;
    while backup.exists() {
        backup = sibling(&base, &format!("-{n}"));
        n += 1;
    }
    fs::rename(path, &backup)?;
    Ok(LoadOutcome::Recovered { backup })
}

/// Copies the file at `path` to `<name>.v<from>` beside it (`-1`, `-2`… when taken), before
/// Hold writes it at the current version: what it held stays at hand. Gives the copy.
///
/// # Errors
///
/// When the copy fails.
pub fn keep_copy(path: &Path, from: u32) -> io::Result<PathBuf> {
    keep_copy_with(path, from, |from, to| fs::copy(from, to))
}

/// [`keep_copy`] with `copy` doing the copying (the tests: a copy that fails half way).
fn keep_copy_with(
    path: &Path,
    from: u32,
    copy_file: impl FnOnce(&Path, &Path) -> io::Result<u64>,
) -> io::Result<PathBuf> {
    let base = sibling(path, &format!(".v{from}"));
    let mut copy = base.clone();
    let mut n = 1;
    while copy.exists() {
        copy = sibling(&base, &format!("-{n}"));
        n += 1;
    }
    if let Err(e) = copy_file(path, &copy) {
        // (a copy left half done would push the next one to `-1`, `-2`… one a second)
        let _ = fs::remove_file(&copy);
        return Err(e);
    }
    Ok(copy)
}

/// Writes `settings` to `path` atomically (see [`write_atomic`]).
///
/// # Errors
///
/// [`SettingsError::Io`] on any filesystem failure, [`SettingsError::Json`] if
/// serialization fails.
pub fn save(path: &Path, settings: &Settings) -> Result<(), SettingsError> {
    write_atomic(path, &serde_json::to_vec_pretty(settings)?)?;
    Ok(())
}

/// Writes `settings` laid over `document` (see [`merged`]) to `path` atomically, and gives
/// back the document and the bytes written.
///
/// # Errors
///
/// [`SettingsError::Io`] on any filesystem failure, [`SettingsError::Json`] if
/// serialization fails.
pub fn save_merged(
    path: &Path,
    document: &serde_json::Value,
    settings: &Settings,
) -> Result<(serde_json::Value, Vec<u8>), SettingsError> {
    let out = merged(document, settings);
    let mut bytes = serde_json::to_vec_pretty(&out)?;
    bytes.push(b'\n');
    write_atomic(path, &bytes)?;
    Ok((out, bytes))
}

/// Writes `bytes` to `path` through a temporary sibling (`<name>.tmp`), flushed to disk
/// then renamed over `path`, so that a crash never leaves half a file. Creates the
/// containing folder when missing; removes the temporary file when the rename fails.
///
/// # Errors
///
/// When the folder, the temporary file, the flush or the rename fails.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let tmp = sibling(path, ".tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// `path` with `suffix` appended to its file name.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{PaneSession, Session, TabSession};
    use crate::sort::{SortDir, SortKey, SortSpec};
    use crate::state::View;

    /// A fresh, empty folder under the system's temporary folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "hold-settings-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn file() -> (TempDir, PathBuf) {
        let dir = TempDir::new();
        let path = dir.0.join("settings.json");
        (dir, path)
    }

    fn backups(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("settings.json.bad-")
            })
            .collect()
    }

    fn some_settings() -> Settings {
        Settings {
            show_hidden: true,
            session: Session {
                panes: vec![PaneSession {
                    tabs: vec![
                        TabSession {
                            path: r"D:\Projets".into(),
                            sort: SortSpec {
                                key: SortKey::Size,
                                dir: SortDir::Desc,
                            },
                            view: View::Icons,
                            locked: true,
                            group_by: Default::default(),
                        },
                        TabSession {
                            path: r"C:\".into(),
                            sort: SortSpec::default(),
                            view: View::Details,
                            locked: false,
                            group_by: Default::default(),
                        },
                    ],
                    active: 1,
                }],
                active_pane: 0,
                split: false,
            },
            ..Settings::default()
        }
    }

    #[test]
    fn a_copy_kept_beside_holds_the_bytes_and_never_replaces_one() {
        let (d, path) = file();
        fs::write(&path, b"{\"version\":2}").unwrap();
        let first = keep_copy(&path, 2).unwrap();
        assert_eq!(first, d.0.join("settings.json.v2"));
        assert_eq!(fs::read(&first).unwrap(), b"{\"version\":2}");
        fs::write(&path, b"{\"version\":1}").unwrap();
        let second = keep_copy(&path, 2).unwrap();
        assert_eq!(second, d.0.join("settings.json.v2-1"));
        assert_eq!(
            fs::read(&first).unwrap(),
            b"{\"version\":2}",
            "kept as it was"
        );
        assert_eq!(fs::read(&second).unwrap(), b"{\"version\":1}");
    }

    /// A copy that fails half way (the disk full) leaves nothing beside: tried again, the
    /// copy keeps its name, not `.v2-1`, `.v2-2`… one a second (m1 of the review).
    #[test]
    fn a_copy_that_fails_half_way_leaves_nothing_and_keeps_the_name() {
        let (d, path) = file();
        fs::write(&path, b"{\"version\":2}").unwrap();
        let failed = keep_copy_with(&path, 2, |_, to| {
            fs::write(to, b"{\"ver").unwrap();
            Err(io::Error::other("disk full"))
        });
        assert!(failed.is_err());
        assert!(
            !d.0.join("settings.json.v2").exists(),
            "nothing left beside"
        );
        assert_eq!(keep_copy(&path, 2).unwrap(), d.0.join("settings.json.v2"));
    }

    #[test]
    fn save_then_load_round_trips() {
        let (_d, path) = file();
        let s = some_settings();
        save(&path, &s).unwrap();
        match load(&path).unwrap() {
            LoadOutcome::Loaded(got, notes) => {
                assert_eq!(*got, s);
                assert!(notes.is_empty());
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn missing_file_is_first_run() {
        let (_d, path) = file();
        assert!(matches!(load(&path).unwrap(), LoadOutcome::FirstRun));
    }

    #[test]
    fn missing_fields_take_defaults() {
        let (_d, path) = file();
        fs::write(&path, r#"{"version":1}"#).unwrap();
        match load(&path).unwrap() {
            LoadOutcome::Loaded(s, _) => assert_eq!(*s, Settings::default()),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn garbage_is_backed_up_and_recovered() {
        let (d, path) = file();
        fs::write(&path, "{{{").unwrap();
        let LoadOutcome::Recovered { backup } = load(&path).unwrap() else {
            panic!("expected Recovered");
        };
        assert_eq!(fs::read_to_string(&backup).unwrap(), "{{{");
        assert!(!path.exists());
        assert_eq!(backups(&d.0), vec![backup]);
    }

    #[test]
    fn truncated_file_is_recovered() {
        let (d, path) = file();
        let full = serde_json::to_string(&some_settings()).unwrap();
        fs::write(&path, &full[..full.len() / 2]).unwrap();
        assert!(matches!(
            load(&path).unwrap(),
            LoadOutcome::Recovered { .. }
        ));
        assert_eq!(backups(&d.0).len(), 1);
    }

    #[test]
    fn wrongly_typed_field_is_recovered() {
        let (d, path) = file();
        fs::write(&path, r#"{"version":1,"showHidden":"oui"}"#).unwrap();
        assert!(matches!(
            load(&path).unwrap(),
            LoadOutcome::Recovered { .. }
        ));
        assert_eq!(backups(&d.0).len(), 1);
    }

    #[test]
    fn a_second_bad_file_in_the_same_second_gets_its_own_backup() {
        let (d, path) = file();
        fs::write(&path, "{{{").unwrap();
        load(&path).unwrap();
        fs::write(&path, "[[[").unwrap();
        load(&path).unwrap();
        assert_eq!(backups(&d.0).len(), 2);
    }

    #[test]
    fn newer_version_is_reported_not_rewritten() {
        let (d, path) = file();
        let text = r#"{"version":99,"future":true}"#;
        fs::write(&path, text).unwrap();
        assert!(matches!(
            load(&path).unwrap(),
            LoadOutcome::Newer { found: 99 }
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(backups(&d.0).is_empty());
    }

    #[test]
    fn save_is_atomic() {
        let (d, path) = file();
        save(&path, &Settings::default()).unwrap();
        save(&path, &some_settings()).unwrap();
        let names: Vec<_> = fs::read_dir(&d.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["settings.json".to_string()]);
    }

    #[test]
    fn write_atomic_creates_the_folder_replaces_and_leaves_no_tmp() {
        let d = TempDir::new();
        let path = d.0.join("sub").join("data.json");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert!(!d.0.join("sub").join("data.json.tmp").exists());
    }

    #[test]
    fn a_typo_in_a_setting_keeps_the_session() {
        let (d, path) = file();
        let text = r#"{"version":2,"showHidden":true,"letters":"quickjump","functionBar":"non",
            "commandHistory":["dir",3,"notepad"],
            "session":{"panes":[{"tabs":[{"path":"D:\\Projets"}]}]}}"#;
        fs::write(&path, text).unwrap();
        match load(&path).unwrap() {
            LoadOutcome::Loaded(s, notes) => {
                assert!(s.show_hidden);
                assert_eq!(s.session.panes[0].tabs[0].path, r"D:\Projets");
                assert_eq!(s.letters, super::super::Letters::QuickFilter);
                assert!(s.function_bar);
                assert_eq!(s.command_history, ["dir", "notepad"]);
                assert_eq!(notes.len(), 3, "{notes:?}");
            }
            other => panic!("unexpected {other:?}"),
        }
        let names: Vec<_> = fs::read_dir(&d.0).unwrap().collect();
        assert_eq!(names.len(), 1, "no .bad file");
    }

    #[test]
    fn v1_file_loads_without_being_rewritten() {
        let (_d, path) = file();
        let text = r#"{"version":1,"showHidden":true}"#;
        fs::write(&path, text).unwrap();
        assert!(matches!(load(&path).unwrap(), LoadOutcome::Loaded(..)));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn read_does_not_rename() {
        let (d, path) = file();
        fs::write(&path, "{ broken").unwrap();
        assert!(matches!(
            read(&fs::read(&path).unwrap()),
            Err(Unreadable::Content(_))
        ));
        assert!(matches!(
            read(br#"{"version": 99}"#),
            Err(Unreadable::Newer { found: 99 })
        ));
        assert!(backups(&d.0).is_empty());
        assert!(path.exists());
    }

    /// A file as Hold 0.5.0 wrote it, with a key of the user's own and a key order of
    /// their own: read, then saved with one change, it keeps both.
    #[test]
    fn a_v050_file_reads_and_writes_without_loss() {
        let (_d, path) = file();
        let text = r#"{
  "showHidden": false,
  "version": 2,
  "comment": "mes réglages",
  "session": { "panes": [ { "tabs": [ { "path": "D:\\Projets", "sort": { "key": "name", "dir": "asc" }, "view": "details", "locked": false } ], "active": 0 } ], "activePane": 0, "split": false },
  "keymap": [ { "action": "tabNew", "keys": ["Ctrl+N"] }, { "action": "notYetInHold", "keys": ["F1"] } ],
  "favorites": [ { "name": "Projets", "path": "D:\\Projets", "icon": "mine" } ],
  "letters": "quickJump"
}"#;
        fs::write(&path, text).unwrap();
        let r = read(&fs::read(&path).unwrap()).unwrap();
        let mut s = r.settings.clone();
        s.show_hidden = true;
        let (written, _) = save_merged(&path, &r.document, &s).unwrap();
        let again = read(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(again.settings, s);
        assert_eq!(again.document, written);
        let keys: Vec<&str> = again
            .document
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            &keys[..7],
            [
                "showHidden",
                "version",
                "comment",
                "session",
                "keymap",
                "favorites",
                "letters"
            ]
        );
        assert_eq!(again.document["comment"], "mes réglages");
        assert_eq!(again.document["keymap"][1]["action"], "notYetInHold");
        assert_eq!(again.document["favorites"][0]["icon"], "mine");
    }
}
