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
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&text) else {
        return recover(path);
    };
    let version = match value.get("version") {
        None => SETTINGS_VERSION,
        Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
            Some(n) => n,
            None => return recover(path),
        },
    };
    if version > SETTINGS_VERSION {
        return Ok(LoadOutcome::Newer { found: version });
    }
    let notes = lenient_notes(&value);
    match migrate(value, version) {
        Ok(settings) => Ok(LoadOutcome::Loaded(Box::new(settings), notes)),
        Err(SettingsError::Io(e)) => Err(e.into()),
        Err(_) => recover(path),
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
                        },
                        TabSession {
                            path: r"C:\".into(),
                            sort: SortSpec::default(),
                            view: View::Details,
                            locked: false,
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
                assert_eq!(s.letters, super::super::Letters::CommandLine);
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
}
