//! Temporary copies of what is in an archive: `%TEMP%\Hold\<pid>-<start time>\<n>\`, a folder for
//! each Hold that runs, with one folder in it for each copy.
//!
//! A copy goes with what needed it ([`TempFolder`]), or with Hold when a program was given it
//! ([`TempDir::clear`]). What a Hold that ended badly left goes when another starts ([`sweep`]).
//! No link is ever gone through: a folder that is one is neither used nor emptied.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// This Hold's folder. Nothing is made before the first copy.
#[derive(Debug)]
pub struct TempDir {
    root: PathBuf,
    dir: PathBuf,
    next: AtomicU64,
    cleared: AtomicBool,
}

impl TempDir {
    /// The folder, in `root`, of the process `pid` started at `started`.
    pub fn new(root: PathBuf, pid: u32, started: u64) -> Arc<Self> {
        Arc::new(Self {
            dir: root.join(format!("{pid}-{started}")),
            root,
            next: AtomicU64::new(1),
            cleared: AtomicBool::new(false),
        })
    }

    /// Where the copies are; it may not be there yet.
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// A new empty folder for one copy.
    ///
    /// # Errors
    ///
    /// The system's; also when a folder on the way is a link, or once all is cleared.
    pub fn folder(&self) -> io::Result<TempFolder> {
        for dir in [&self.root, &self.dir] {
            match std::fs::create_dir(dir) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ if !is_real(dir) => return Err(io::ErrorKind::NotADirectory.into()),
                _ => {}
            }
        }
        if self.cleared.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let at = self
            .dir
            .join(self.next.fetch_add(1, Ordering::Relaxed).to_string());
        // (never one that is there: what is in it is not ours)
        std::fs::create_dir(&at)?;
        Ok(TempFolder { at: Some(at) })
    }

    /// Hold closes: all the copies go, but those a program holds open, which the next start
    /// removes. No copy is made any more.
    pub fn clear(&self) {
        self.cleared.store(true, Ordering::SeqCst);
        if is_real(&self.root) {
            remove_copies(&self.dir);
        }
    }
}

/// A folder of [`TempDir`]; it goes when dropped, with what is in it.
#[derive(Debug)]
pub struct TempFolder {
    at: Option<PathBuf>,
}

impl TempFolder {
    /// Where it is.
    pub fn path(&self) -> &Path {
        self.at.as_deref().unwrap_or(Path::new(""))
    }

    /// It stays until Hold closes.
    pub fn keep(mut self) {
        self.at = None;
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        if let Some(at) = &self.at {
            remove(at);
        }
    }
}

/// Removes from `root` the folders of the processes that no longer live, by `lives` (a number and
/// a start time). Only what has exactly such a name, and is a folder of its own, no link.
pub fn sweep(root: &Path, lives: &dyn Fn(u32, u64) -> bool) {
    if !is_real(root) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some((pid, started)) = name.to_str().and_then(owner)
            && !lives(pid, started)
        {
            remove_copies(&root.join(&name));
        }
    }
}

/// The process a folder's name tells, when it is a name this module gives.
fn owner(name: &str) -> Option<(u32, u64)> {
    let (pid, started) = name.split_once('-')?;
    let (pid, started) = (pid.parse().ok()?, started.parse().ok()?);
    (format!("{pid}-{started}") == name).then_some((pid, started))
}

/// Whether `dir` is a folder, and no link to one.
fn is_real(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
}

/// Removes the folder `dir` of a Hold: each copy on its own, so that one a program holds open, which
/// stays, keeps no other.
fn remove_copies(dir: &Path) {
    if !is_real(dir) {
        return;
    }
    for copy in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        remove(&copy.path());
    }
    // (with what is left that is no copy's folder, a link among others: it goes, not where it leads)
    remove(dir);
}

/// Removes the folder `dir` with what is in it; a link in it goes, never what it leads to.
fn remove(dir: &Path) {
    if is_real(dir) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, removed with it.
    struct Own(PathBuf);

    impl Own {
        fn new(name: &str) -> Self {
            let at = std::env::temp_dir().join(format!("hold-temp-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(&at).unwrap();
            Self(at)
        }

        fn file(&self, path: &str) -> PathBuf {
            let at = self.0.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(&at, "x").unwrap();
            at
        }
    }

    impl Drop for Own {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn link(to: &Path, at: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
        #[cfg(windows)]
        {
            // (a junction: a symbolic link asks for a right)
            let made = std::process::Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .args([at, to])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
    }

    fn read_only(file: &Path) {
        let mut may = std::fs::metadata(file).unwrap().permissions();
        may.set_readonly(true);
        std::fs::set_permissions(file, may).unwrap();
    }

    #[test]
    fn a_copy_goes_with_its_folder_and_the_kept_ones_with_hold() {
        let own = Own::new("copies");
        let root = own.0.join("Hold");
        let temp = TempDir::new(root.clone(), 12, 34);
        assert!(!root.exists(), "nothing before the first copy");
        let (one, two) = (temp.folder().unwrap(), temp.folder().unwrap());
        assert_eq!(one.path().parent(), Some(root.join("12-34").as_path()));
        let (a, b) = (one.path().join("a.txt"), two.path().join("a.txt"));
        for file in [&a, &b] {
            std::fs::write(file, "x").unwrap();
            read_only(file);
        }
        drop(one);
        assert!(!a.exists() && b.exists());
        two.keep();
        assert!(b.exists());
        temp.clear();
        assert!(!temp.path().exists());
        assert!(temp.folder().is_err(), "too late");
        assert!(!b.exists());
    }

    /// A program has the copy `file` open and lets no one remove it, for as long as this lives.
    struct Held {
        #[cfg(windows)]
        _open: std::fs::File,
        #[cfg(unix)]
        folder: PathBuf,
    }

    impl Held {
        #[cfg(windows)]
        fn new(file: &Path) -> Self {
            use std::os::windows::fs::OpenOptionsExt;
            let mut open = std::fs::File::options();
            Self {
                _open: open.read(true).share_mode(1).open(file).unwrap(),
            }
        }

        #[cfg(unix)]
        fn new(file: &Path) -> Self {
            // (an open file can be removed there: its folder says no in its place)
            let folder = file.parent().unwrap().to_path_buf();
            Self::allow(&folder, 0o555);
            Self { folder }
        }

        #[cfg(unix)]
        fn allow(folder: &Path, mode: u32) {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(folder, PermissionsExt::from_mode(mode)).unwrap();
        }
    }

    #[cfg(unix)]
    impl Drop for Held {
        fn drop(&mut self) {
            Self::allow(&self.folder, 0o755);
        }
    }

    /// One copy a program holds open keeps no other.
    #[test]
    fn a_copy_held_open_keeps_no_other() {
        let own = Own::new("held");
        let copies = |of: &str| {
            let all: Vec<PathBuf> = (1..=12)
                .map(|n| own.file(&format!("Hold/{of}/{n}/a.txt")))
                .collect();
            all.iter().for_each(|f| read_only(f));
            all
        };
        let only_the_held = |all: &[PathBuf]| {
            let left: Vec<_> = all.iter().filter(|f| f.exists()).collect();
            assert_eq!(left, [&all[4]]);
        };
        let root = own.0.join("Hold");
        let (mine, dead) = (copies("12-34"), copies("10-100"));
        let held = [Held::new(&mine[4]), Held::new(&dead[4])];
        TempDir::new(root.clone(), 12, 34).clear();
        only_the_held(&mine);
        sweep(&root, &|_, _| false);
        only_the_held(&dead);
        // let go, it goes at the next start
        drop(held);
        sweep(&root, &|_, _| false);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    }

    #[test]
    fn sweep_spares_a_living_hold() {
        let own = Own::new("sweep");
        let dead = own.file("10-100/1/a.txt");
        read_only(&dead);
        let reused = own.file("20-100/1/a.txt");
        let living = own.file("20-200/1/a.txt");
        // names this module does not give
        let others = [
            "010-100",
            "10-0100",
            "+10-100",
            "10",
            "10-",
            "-100",
            "10-100-1",
            "10-100 ",
            "x-1",
            "photos",
            "99999999999-1",
        ];
        let others: Vec<PathBuf> = others
            .iter()
            .filter(|n| !cfg!(windows) || !n.ends_with(' '))
            .map(|n| own.file(&format!("{n}/a.txt")))
            .collect();
        let file = own.file("30-100");
        sweep(&own.0, &|pid, started| (pid, started) == (20, 200));
        assert!(!dead.parent().unwrap().parent().unwrap().exists());
        assert!(!reused.exists(), "its number is another process's now");
        assert!(living.exists());
        assert!(others.iter().all(|f| f.exists()), "{others:?}");
        assert!(file.exists());
    }

    #[test]
    fn sweep_never_goes_through_a_link() {
        let own = Own::new("links");
        let precious = own.file("ailleurs/precieux.txt");
        let elsewhere = precious.parent().unwrap();
        let inside = own.file("ailleurs/10-100/1/precieux.txt");
        let root = own.0.join("Hold");
        std::fs::create_dir(&root).unwrap();
        // one with the name of a Hold, and one in the folder of a Hold
        link(elsewhere, &root.join("10-100"));
        std::fs::create_dir_all(root.join("20-100")).unwrap();
        link(elsewhere, &root.join("20-100").join("1"));
        sweep(&root, &|_, _| false);
        assert!(!root.join("20-100").exists());
        assert!(precious.exists() && inside.exists());
        // the folder of all is itself a link
        let led = own.0.join("mene");
        link(elsewhere, &led);
        sweep(&led, &|_, _| false);
        assert!(inside.exists());
        let temp = TempDir::new(led, 10, 100);
        assert!(temp.folder().is_err(), "nor is a copy made there");
        temp.clear();
        assert!(inside.exists());
    }
}
