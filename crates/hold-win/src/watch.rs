// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/watch.rs at 00303a5, adapted for Hold.

//! A folder's change notifications (`ReadDirectoryChangesW`, through the `notify` crate),
//! without its subfolders, as the names that changed.
//!
//! Adapted for Hold: the grouping of a burst into one packet (150 ms of quiet, at least every
//! 750 ms, a rescan past 256 names) moved to `hold-engine`'s watch service, where it is tested
//! on Linux; here each notification is turned into the names of the folder it touched, or a
//! rescan. A rename by another program is told as such too, so that the new entry keeps the
//! old one's mark.

use std::path::{Path, PathBuf};

use notify::event::{ModifyKind, RenameMode};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Keeps the watch alive; drop to stop it.
pub struct DirWatch {
    _w: RecommendedWatcher,
}

/// One change notification of a watched folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Names directly in the folder that were added, removed, renamed from or to, or changed.
    Names(Vec<String>),
    /// An item of the folder was renamed from `from` to `to` (both names also come in
    /// [`Event::Names`]).
    Renamed {
        /// The old name.
        from: String,
        /// The new name.
        to: String,
    },
    /// The names cannot be told (the system dropped events, the folder itself changed, an
    /// error): the folder is to be listed again.
    Rescan,
}

/// The watched folder's path as compared: without `\\?\`, a trailing `\`, or case.
fn folded(p: &Path) -> String {
    p.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// What a notification's path is to the watched folder.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    /// An item directly in it, by its name.
    Name(String),
    /// The folder itself: deleted, renamed, moved away; or its date changed.
    Itself,
    /// Another item of its parent: nothing to do with it.
    Beside,
    /// Anything else.
    Other,
}

/// What `p` is to the folder `watched` ([`folded`]), whose parent is `parent`.
fn seen(watched: &str, parent: Option<&str>, p: &Path) -> Seen {
    let path = folded(p);
    if path == watched {
        return Seen::Itself;
    }
    let up = p.parent().map(folded);
    if up.as_deref() == Some(watched) {
        return match p.file_name().and_then(|n| n.to_str()) {
            Some(name) => Seen::Name(name.to_string()),
            None => Seen::Other,
        };
    }
    if parent.is_some() && up.as_deref() == parent {
        return Seen::Beside;
    }
    Seen::Other
}

/// `dir` as `notify` can open it: past MAX_PATH, with the `\\?\` prefix (notify opens the
/// folder without it, which fails there, and the list would silently stop following the
/// disk).
fn openable(dir: &Path) -> PathBuf {
    if dir.as_os_str().len() >= 240 {
        use std::os::windows::ffi::OsStringExt;
        let mut long = crate::wide::long_path(dir);
        long.pop(); // NUL
        PathBuf::from(std::ffi::OsString::from_wide(&long))
    } else {
        dir.to_path_buf()
    }
}

/// Watches `dir`, without its subfolders, and calls `on_event` (from `notify`'s thread) with
/// each notification. Fails for a folder Windows cannot watch (some network shares, virtual
/// folders), or that is not there.
///
/// Windows tells nothing in a folder deleted while it is watched: its parent is watched too,
/// for the folder itself only: its going away gives a rescan (whose listing finds the folder
/// gone).
///
/// # Errors
///
/// `notify`'s, when the watch cannot be set.
pub fn watch_dir(
    dir: &Path,
    on_event: impl Fn(Event) + Send + 'static,
) -> anyhow::Result<DirWatch> {
    let watched = folded(dir);
    let parent = dir.parent().filter(|p| !p.as_os_str().is_empty());
    let parent_folded = parent.map(folded);
    // the last "renamed from" name, waiting for its "renamed to"
    let mut renamed_from: Option<String> = None;
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let ev = match res {
            Ok(ev) => ev,
            Err(_) => {
                on_event(Event::Rescan);
                return;
            }
        };
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        if ev.need_rescan() || ev.paths.is_empty() {
            on_event(Event::Rescan);
            return;
        }
        let mut names = Vec::with_capacity(ev.paths.len());
        for p in &ev.paths {
            match seen(&watched, parent_folded.as_deref(), p) {
                Seen::Name(name) => names.push(name),
                Seen::Beside => {}
                // (its parent sees its date change with each change in it: only its going
                // away counts)
                Seen::Itself
                    if !matches!(
                        ev.kind,
                        EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
                    ) => {}
                Seen::Itself | Seen::Other => {
                    on_event(Event::Rescan);
                    return;
                }
            }
        }
        if names.is_empty() {
            return;
        }
        match ev.kind {
            EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                renamed_from = names.first().cloned();
                on_event(Event::Names(names));
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
                let from = renamed_from.take();
                on_event(Event::Names(names.clone()));
                if let (Some(from), Some(to)) = (from, names.into_iter().next()) {
                    on_event(Event::Renamed { from, to });
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if names.len() == 2 => {
                renamed_from = None;
                on_event(Event::Names(names.clone()));
                on_event(Event::Renamed {
                    from: names[0].clone(),
                    to: names[1].clone(),
                });
            }
            _ => {
                renamed_from = None;
                on_event(Event::Names(names));
            }
        }
    })?;
    w.watch(&openable(dir), RecursiveMode::NonRecursive)?;
    if let Some(parent) = parent {
        // (a parent that cannot be watched only loses the folder's own deletion)
        let _ = w.watch(&openable(parent), RecursiveMode::NonRecursive);
    }
    Ok(DirWatch { _w: w })
}

/// Watches `root` and all its subfolders for the name index of a volume without a change
/// journal: calls `on_changed` (from `notify`'s thread) with the folder something was added,
/// removed, renamed or changed in, or `None` when Windows lost track (its buffer overflowed:
/// walk again). The watch holds the root open until it is dropped: drop it to let an external
/// drive be ejected.
///
/// # Errors
///
/// `notify`'s, when the watch cannot be set (a share that does not report, a root gone).
pub fn watch_tree(
    root: &Path,
    on_changed: impl Fn(Option<PathBuf>) + Send + 'static,
) -> anyhow::Result<DirWatch> {
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let ev = match res {
            Ok(ev) => ev,
            Err(_) => {
                on_changed(None);
                return;
            }
        };
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        if ev.need_rescan() {
            on_changed(None);
            return;
        }
        for p in &ev.paths {
            if let Some(parent) = p.parent() {
                on_changed(Some(parent.to_path_buf()));
            }
        }
    })?;
    w.watch(&openable(root), RecursiveMode::Recursive)?;
    Ok(DirWatch { _w: w })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// A folder of its own under the temporary folder, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("hold-{tag}-{}", std::process::id()));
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

    /// Waits up to 20 s for `done` to say yes about the events so far.
    fn wait_for(got: &Mutex<Vec<Event>>, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
        let start = Instant::now();
        loop {
            let events = got.lock().unwrap().clone();
            if done(&events) || start.elapsed() > Duration::from_secs(20) {
                return events;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn names(events: &[Event]) -> BTreeSet<String> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::Names(n) => Some(n.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// A file created, one renamed and one deleted by the test come with their names, the
    /// rename as such; each reads back as listed: there or gone.
    #[test]
    fn created_renamed_and_deleted_files_come_with_their_names() {
        let dir = TempDir::new("watch-names");
        std::fs::write(dir.0.join("ancien.txt"), b"x").unwrap();
        std::fs::write(dir.0.join("à effacer.txt"), b"x").unwrap();
        let got = Arc::new(Mutex::new(Vec::<Event>::new()));
        let g2 = got.clone();
        let w = watch_dir(&dir.0, move |e| g2.lock().unwrap().push(e)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(dir.0.join("nouvel été.txt"), b"x").unwrap();
        std::fs::rename(dir.0.join("ancien.txt"), dir.0.join("Nouveau Nom.txt")).unwrap();
        std::fs::remove_file(dir.0.join("à effacer.txt")).unwrap();
        let want: BTreeSet<String> = [
            "nouvel été.txt",
            "ancien.txt",
            "Nouveau Nom.txt",
            "à effacer.txt",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let events = wait_for(&got, |e| {
            names(e) == want && e.iter().any(|e| matches!(e, Event::Renamed { .. }))
        });
        assert!(!events.contains(&Event::Rescan), "{events:?}");
        assert_eq!(names(&events), want);
        assert!(
            events.contains(&Event::Renamed {
                from: "ancien.txt".into(),
                to: "Nouveau Nom.txt".into()
            }),
            "{events:?}"
        );
        let read = crate::stat::stat_names(
            &dir.0,
            &[
                "Nouveau Nom.txt".into(),
                "à effacer.txt".into(),
                "nouveau nom.TXT".into(),
            ],
        )
        .unwrap();
        assert_eq!(read.len(), 3);
        assert_eq!(
            read[0].entry.as_ref().map(|e| &*e.name),
            Some("Nouveau Nom.txt")
        );
        assert_eq!(read[1].entry, None, "a name deleted reads as gone");
        assert_eq!(
            read[2].entry.as_ref().map(|e| &*e.name),
            Some("Nouveau Nom.txt"),
            "the disk's spelling"
        );
        drop(w);
    }

    /// The folder itself deleted: a rescan (its listing then finds it gone).
    #[test]
    fn the_folder_itself_deleted_asks_for_a_rescan() {
        let parent = TempDir::new("watch-gone");
        let dir = parent.0.join("parti");
        std::fs::create_dir_all(&dir).unwrap();
        let got = Arc::new(Mutex::new(Vec::<Event>::new()));
        let g2 = got.clone();
        let w = watch_dir(&dir, move |e| g2.lock().unwrap().push(e)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::remove_dir(&dir).unwrap();
        let events = wait_for(&got, |e| e.contains(&Event::Rescan));
        assert!(events.contains(&Event::Rescan), "{events:?}");
        assert!(
            crate::stat::stat_names(&dir, &["x".into()]).is_err(),
            "nothing can be read in a folder gone"
        );
        drop(w);
    }

    #[test]
    fn a_folder_that_is_not_there_cannot_be_watched() {
        let parent = TempDir::new("watch-absent");
        assert!(watch_dir(&parent.0.join("absent"), |_| {}).is_err());
    }

    #[test]
    fn only_names_directly_in_the_folder_count() {
        let w = folded(Path::new(r"\\?\C:\Données\"));
        assert_eq!(w, r"c:\données");
        let up = Some(r"c:");
        assert_eq!(
            seen(&w, up, Path::new(r"C:\DONNÉES\a.txt")),
            Seen::Name("a.txt".into())
        );
        assert_eq!(
            seen(&w, up, Path::new(r"C:\Données\sous\a.txt")),
            Seen::Other
        );
        assert_eq!(seen(&w, up, Path::new(r"C:\Données")), Seen::Itself);
        assert_eq!(seen(&w, up, Path::new(r"C:\Autre")), Seen::Beside);
    }
}
