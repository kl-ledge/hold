//! Alt F7's disk, read from Windows by `hold-win`: folders listed with their attributes (an
//! online-only file told by them), files opened shared so that nobody is stopped by the
//! search, paths past 260 characters, the threads lowered, spinning disks told apart.

use std::io::{self, Read};
use std::path::Path;

use hold_core::entry::Entry;
use hold_win::listing::ListError;

use crate::finder::{FindSkip, FindSource, Member, members_of};

/// Windows' `ERROR_SHARING_VIOLATION` and `ERROR_LOCK_VIOLATION`.
const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;
/// Windows' `ERROR_DEVICE_NOT_CONNECTED`: the drive was unplugged.
const DEVICE_NOT_CONNECTED: u32 = 1167;

/// How many entries a listing hands over at once.
const LIST_BATCH: usize = 4096;

/// [`FindSource`] on Windows.
pub struct WinFind;

impl FindSource for WinFind {
    fn list(&self, dir: &Path) -> Result<Vec<Entry>, FindSkip> {
        let mut entries = Vec::new();
        hold_win::listing::list_dir(dir, LIST_BATCH, &|| false, &mut |batch| {
            entries.extend(batch)
        })
        .map_err(|e| skip_of_listing(&e))?;
        Ok(entries)
    }

    fn open_read(&self, file: &Path) -> Result<Box<dyn Read + Send>, FindSkip> {
        hold_win::read::open_shared(file)
            .map(|f| Box::new(f) as Box<dyn Read + Send>)
            .map_err(|e| skip_of(&e))
    }

    fn members(
        &self,
        file: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<Member>>, FindSkip> {
        members_of(file, cancelled)
    }

    fn spinning(&self, root: &Path) -> bool {
        hold_win::disk::disk_info(root).seek_penalty == Some(true)
    }

    fn lower_thread(&self, spinning: bool) {
        hold_win::idle::lower_this_thread(spinning);
    }
}

/// Why a folder could not be listed. A drive unplugged meanwhile is gone (decision 74): the
/// measure asks its root and stops with what it found. Only the walks read it this way: a pane
/// still lists `ListError::Os(1167)` as before.
fn skip_of_listing(e: &ListError) -> FindSkip {
    match e {
        ListError::NotFound | ListError::NoMedia | ListError::NotReady => FindSkip::Gone,
        ListError::Os(DEVICE_NOT_CONNECTED) => FindSkip::Gone,
        _ => FindSkip::Refused,
    }
}

/// Why a file could not be opened.
fn skip_of(e: &io::Error) -> FindSkip {
    match e.raw_os_error() {
        Some(SHARING_VIOLATION | LOCK_VIOLATION) => FindSkip::Locked,
        Some(e) if e == DEVICE_NOT_CONNECTED as i32 => FindSkip::Gone,
        _ if e.kind() == io::ErrorKind::NotFound => FindSkip::Gone,
        _ => FindSkip::Refused,
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use hold_core::listing::TabId;
    use hold_core::search::{Advanced, ContentRule, Places};

    use super::*;
    use crate::finder::{FindEnd, FindSink, Finder, Found, NoIndex, Progress, is_online_only};

    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hold-winfind-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(hold_win::wide::verbatim(&dir));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct Rec(Mutex<Sender<(Vec<Found>, Option<FindEnd>)>>);

    impl FindSink for Rec {
        fn found(&self, _: TabId, _: u64, batch: Vec<Found>) {
            let _ = self.0.lock().unwrap().send((batch, None));
        }
        fn progress(&self, _: TabId, _: u64, _: Progress) {}
        fn ended(&self, _: TabId, _: u64, end: FindEnd) {
            let _ = self.0.lock().unwrap().send((Vec::new(), Some(end)));
        }
    }

    fn run(rule: Advanced) -> (Vec<Found>, FindEnd) {
        let (tx, rx): (_, Receiver<_>) = mpsc::channel();
        let finder = Finder::new(Arc::new(WinFind), Arc::new(NoIndex));
        let utc = Arc::new(hold_core::format::FixedOffset(0));
        finder.start(TabId(1), 1, rule, utc, Arc::new(Rec(Mutex::new(tx))));
        let mut found = Vec::new();
        loop {
            let (batch, end) = rx.recv_timeout(Duration::from_secs(20)).unwrap();
            found.extend(batch);
            if let Some(end) = end {
                return (found, end);
            }
        }
    }

    fn by_content(dir: &Path, text: &str) -> Advanced {
        let mut rule = Advanced::named("", Places::Folders(vec![dir.to_path_buf()]));
        rule.content = Some(ContentRule {
            text: text.into(),
            case: false,
            whole_words: false,
            regex: false,
        });
        rule
    }

    /// Decision 74: a drive unplugged meanwhile (`ERROR_DEVICE_NOT_CONNECTED`, 1167) is gone, not
    /// refused, so the measure stops with what it found; a folder refused stays refused.
    #[test]
    fn a_drive_unplugged_is_gone_not_refused() {
        for e in [
            ListError::NotFound,
            ListError::NoMedia,
            ListError::NotReady,
            ListError::Os(DEVICE_NOT_CONNECTED),
        ] {
            assert_eq!(skip_of_listing(&e), FindSkip::Gone, "{e:?}");
        }
        for e in [ListError::AccessDenied, ListError::Os(1117)] {
            assert_eq!(skip_of_listing(&e), FindSkip::Refused, "{e:?}");
        }
        let unplugged = io::Error::from_raw_os_error(DEVICE_NOT_CONNECTED as i32);
        assert_eq!(skip_of(&unplugged), FindSkip::Gone);
        assert_eq!(skip_of(&io::Error::from_raw_os_error(5)), FindSkip::Refused);
    }

    #[test]
    fn offline_attribute_is_online_only() {
        for bit in 0..32 {
            let attrs = 1u32 << bit;
            assert_eq!(
                is_online_only(attrs),
                hold_win::read::is_online_only(attrs),
                "bit {bit}"
            );
        }
        let dir = temp("offline");
        std::fs::write(dir.join("ici.txt"), b"facture").unwrap();
        let mut cloud = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .attributes(FILE_ATTRIBUTE_OFFLINE)
            .open(dir.join("nuage.txt"))
            .unwrap();
        io::Write::write_all(&mut cloud, b"facture").unwrap();
        drop(cloud);
        let listed = WinFind.list(&dir).unwrap();
        let nuage = listed.iter().find(|e| &*e.name == "nuage.txt").unwrap();
        assert!(is_online_only(nuage.attrs), "{:#x}", nuage.attrs);

        let (found, end) = run(by_content(&dir, "facture"));
        assert_eq!(
            found.iter().map(|f| f.path.clone()).collect::<Vec<_>>(),
            [dir.join("ici.txt")]
        );
        assert_eq!(end.online, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Utilisation du disque on a real folder: a junction is neither followed nor counted, a
    /// file online only is counted by its size.
    #[test]
    fn the_measure_skips_junctions_and_counts_online_only_files() {
        let dir = temp("usage");
        std::fs::create_dir_all(dir.join("sous")).unwrap();
        std::fs::write(dir.join("a.txt"), b"abc").unwrap();
        std::fs::write(dir.join(r"sous\b.txt"), b"12345").unwrap();
        let mut cloud = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .attributes(FILE_ATTRIBUTE_OFFLINE)
            .open(dir.join("nuage.txt"))
            .unwrap();
        io::Write::write_all(&mut cloud, b"1234567").unwrap();
        drop(cloud);
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(dir.join("lien"))
            .arg(dir.join("sous"))
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");

        let (tree, gone) = crate::disk_usage::measure(&WinFind, &dir, &|| false, &mut |_| {});
        assert!(!gone && !tree.stopped());
        assert_eq!(tree.size(0), 3 + 5 + 7, "the junction counts for nothing");
        assert_eq!((tree.files(0), tree.folders(0)), (3, 1));
        assert_eq!(tree.uncounted().online_only, 1);
        assert!(tree.find(&dir.join("lien")).is_none(), "nor is it an entry");
        let _ = std::fs::remove_dir(dir.join("lien"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reading_does_not_lock_the_file() {
        let dir = temp("lock");
        let file = dir.join("facture.txt");
        std::fs::write(&file, b"facture de mars").unwrap();
        let mut reading = WinFind.open_read(&file).unwrap();
        let mut first = [0u8; 4];
        reading.read_exact(&mut first).unwrap();
        // another program writes, renames and deletes it meanwhile
        std::fs::write(&file, b"autre chose").unwrap();
        let moved = dir.join("renomme.txt");
        std::fs::rename(&file, &moved).unwrap();
        std::fs::remove_file(&moved).unwrap();
        drop(reading);
        assert!(!moved.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_paths_over_260() {
        let dir = temp("long");
        let mut deep = dir.clone();
        while deep.as_os_str().len() < 300 {
            deep.push("un-dossier-au-nom-assez-long-pour-depasser");
        }
        std::fs::create_dir_all(hold_win::wide::verbatim(&deep)).unwrap();
        let file = deep.join("facture.txt");
        std::fs::write(hold_win::wide::verbatim(&file), b"la facture").unwrap();
        let (found, end) = run(by_content(&dir, "facture"));
        assert_eq!(end.refused, 0);
        assert!(file.as_os_str().len() > 260);
        assert_eq!(
            found.into_iter().map(|f| f.path).collect::<Vec<_>>(),
            [file]
        );
        let _ = std::fs::remove_dir_all(hold_win::wide::verbatim(&dir));
    }
}
