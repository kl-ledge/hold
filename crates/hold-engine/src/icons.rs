//! The icon service behind the `hold-icon` protocol: a row's key (`hold_core::icons`) in,
//! PNG bytes out, never on the window's thread nor under the state's lock.
//!
//! - A type's icon (`t:md:16`) is painted once per size and kept in memory: every Markdown
//!   file shares it, and asks that come while it is painted wait for that one.
//! - A file's own icon (`f:…`) and a thumbnail (`m:…`) are painted for the file whose path
//!   the `rows` command learned ([`Icons::learn`]). They are not kept here: the WebView keeps
//!   them by URL (a changed file has another key), and thumbnails are kept on disk.
//! - The painter ([`Painter`]) works newest first; a navigation drops the files' paintings
//!   still queued ([`Icons::navigated`]).
//!
//! The painter is a trait, so that the service is tested on Linux with a fake; on Windows
//! it is the shell's (`windows::ShellPainter`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hold_core::icons::IconKey;

/// A picture, encoded as PNG.
pub type Png = Arc<[u8]>;

/// What to do with a picture once painted: `None` when there is none (no picture, a
/// painting dropped).
pub type Done = Box<dyn FnOnce(Option<Png>) + Send>;

/// What a painting is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A type's icon: a file with extension `ext` (lower case, `""` for none), or a folder.
    Type {
        /// The extension.
        ext: String,
        /// A folder rather than a file.
        folder: bool,
    },
    /// This file's own picture.
    File(PathBuf),
}

/// A picture to paint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Of what.
    pub target: Target,
    /// The box it fits in, in device pixels: its width (an icon is square, a thumbnail keeps
    /// its shape)…
    pub width: u32,
    /// … and its height.
    pub height: u32,
    /// The thumbnail if the shell has one (else the icon), rather than the icon.
    pub thumbnail: bool,
}

/// Paints pictures, on threads of its own.
pub trait Painter: Send + Sync + 'static {
    /// Queues `job`; `done` is called once, on a worker, with the picture or `None`.
    fn paint(&self, job: Job, done: Done);
    /// Drops the files' paintings still queued (a type's icon is kept: the next folder
    /// wants it too), each answered `None`.
    fn clear(&self);
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A type's icon at a size: the key of the memory cache.
type TypeKey = (String, bool, u32);

/// How many types' icons are kept in memory; past it, the one asked least recently goes.
const TYPES_KEPT: usize = 1024;

#[derive(Default)]
struct Types {
    /// The icons painted, each with when it was last asked (a count of the asks).
    painted: HashMap<TypeKey, (Png, u64)>,
    asks: u64,
    /// The asks waiting for a painting under way.
    waiting: HashMap<TypeKey, Vec<Done>>,
}

impl Types {
    /// Keeps a type's icon, letting the one asked least recently go when there are
    /// [`TYPES_KEPT`] already.
    fn keep(&mut self, key: TypeKey, png: Png) {
        if self.painted.len() >= TYPES_KEPT && !self.painted.contains_key(&key) {
            let oldest = self
                .painted
                .iter()
                .min_by_key(|(_, (_, asked))| *asked)
                .map(|(k, _)| k.clone());
            if let Some(oldest) = oldest {
                self.painted.remove(&oldest);
            }
        }
        self.painted.insert(key, (png, self.asks));
    }
}

/// How many paths a generation of [`Paths`] holds before it becomes the old one.
const PATHS_KEPT: usize = 16_384;

/// The files of the keys the rows gave out: the current generation and the one before, so
/// that a page kept by the view (a tab shown again) still finds its files.
#[derive(Default)]
struct Paths {
    now: HashMap<String, PathBuf>,
    before: HashMap<String, PathBuf>,
}

impl Paths {
    fn learn(&mut self, key: String, path: PathBuf) {
        if self.now.len() >= PATHS_KEPT {
            self.before = std::mem::take(&mut self.now);
        }
        self.now.insert(key, path);
    }

    fn find(&mut self, key: &str) -> Option<PathBuf> {
        if let Some(p) = self.now.get(key) {
            return Some(p.clone());
        }
        let p = self.before.get(key)?.clone();
        self.learn(key.to_string(), p.clone());
        Some(p)
    }
}

/// The icon service.
pub struct Icons {
    painter: Arc<dyn Painter>,
    types: Arc<Mutex<Types>>,
    paths: Mutex<Paths>,
}

impl Icons {
    /// A service painting with `painter`.
    pub fn new(painter: Arc<dyn Painter>) -> Self {
        Self {
            painter,
            types: Arc::default(),
            paths: Mutex::default(),
        }
    }

    /// The files of a page's keys (`RowsPage::paths`), learned once the state's lock is
    /// released.
    pub fn learn(&self, paths: &[(String, PathBuf)]) {
        let mut known = lock(&self.paths);
        for (key, path) in paths {
            known.learn(key.clone(), path.clone());
        }
    }

    /// The picture of `key` for a display at `scale` (the WebView's device pixel ratio),
    /// handed to `done`: at once for a type's icon painted already, from a worker
    /// otherwise; `None` for a key that is not one, or a file no page gave out.
    pub fn get(&self, key: &str, scale: f64, done: Done) {
        let Ok(key) = key.parse::<IconKey>() else {
            return done(None);
        };
        let (width, height) = key.bounds();
        let (width, height) = (device_px(width, scale), device_px(height, scale));
        match key {
            IconKey::Type { ext, folder, .. } => self.type_icon((ext, folder, width), done),
            IconKey::File { .. } | IconKey::Thumb { .. } => {
                let Some(path) = lock(&self.paths).find(&key.to_string()) else {
                    return done(None);
                };
                let thumbnail = matches!(key, IconKey::Thumb { .. });
                self.painter.paint(
                    Job {
                        target: Target::File(path),
                        width,
                        height,
                        thumbnail,
                    },
                    done,
                );
            }
        }
    }

    fn type_icon(&self, key: TypeKey, done: Done) {
        {
            let mut types = lock(&self.types);
            types.asks += 1;
            let now = types.asks;
            if let Some((png, asked)) = types.painted.get_mut(&key) {
                *asked = now;
                let png = png.clone();
                drop(types);
                return done(Some(png));
            }
            if let Some(waiting) = types.waiting.get_mut(&key) {
                waiting.push(done);
                return;
            }
            types.waiting.insert(key.clone(), vec![done]);
        }
        let types = self.types.clone();
        let job = Job {
            target: Target::Type {
                ext: key.0.clone(),
                folder: key.1,
            },
            width: key.2,
            height: key.2,
            thumbnail: false,
        };
        self.painter.paint(
            job,
            Box::new(move |png| {
                let waiting = {
                    let mut types = lock(&types);
                    if let Some(png) = &png {
                        types.keep(key.clone(), png.clone());
                    }
                    types.waiting.remove(&key).unwrap_or_default()
                };
                for done in waiting {
                    done(png.clone());
                }
            }),
        );
    }

    /// A navigation: the files' paintings still queued were for the folder left.
    pub fn navigated(&self) {
        self.painter.clear();
    }
}

/// `size` CSS pixels at `scale`, in device pixels: 16 at 150 % is 24. At most 256, the
/// biggest icon there is.
fn device_px(size: u32, scale: f64) -> u32 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale.min(4.0)
    } else {
        1.0
    };
    ((f64::from(size) * scale).round() as u32).clamp(1, 256)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A painter that keeps its jobs until the test answers them.
    #[derive(Default)]
    struct Fake {
        jobs: Mutex<Vec<(Job, Done)>>,
        cleared: Mutex<usize>,
    }

    impl Painter for Fake {
        fn paint(&self, job: Job, done: Done) {
            lock(&self.jobs).push((job, done));
        }

        fn clear(&self) {
            *lock(&self.cleared) += 1;
            let jobs: Vec<_> = lock(&self.jobs).drain(..).collect();
            for (job, done) in jobs {
                if matches!(job.target, Target::File(_)) {
                    done(None);
                } else {
                    // (a type's icon stays queued)
                    lock(&self.jobs).push((job, done));
                }
            }
        }
    }

    impl Fake {
        fn jobs(&self) -> Vec<Job> {
            lock(&self.jobs).iter().map(|(j, _)| j.clone()).collect()
        }

        /// Answers every job with a one-byte picture of its size.
        fn answer_all(&self) {
            let jobs: Vec<_> = lock(&self.jobs).drain(..).collect();
            for (job, done) in jobs {
                done(Some(Arc::from(vec![job.width as u8])));
            }
        }
    }

    fn service() -> (Arc<Fake>, Icons) {
        let fake = Arc::new(Fake::default());
        (fake.clone(), Icons::new(fake))
    }

    /// Asks `key` and returns where its answer comes.
    fn ask(icons: &Icons, key: &str, scale: f64) -> mpsc::Receiver<Option<Png>> {
        let (tx, rx) = mpsc::channel();
        icons.get(
            key,
            scale,
            Box::new(move |png| {
                let _ = tx.send(png);
            }),
        );
        rx
    }

    #[test]
    fn a_type_s_icon_is_painted_once_for_all_its_files() {
        let (fake, icons) = service();
        let first = ask(&icons, "t:md:16", 1.0);
        let second = ask(&icons, "t:md:16", 1.0);
        assert_eq!(
            fake.jobs(),
            vec![Job {
                target: Target::Type {
                    ext: "md".into(),
                    folder: false
                },
                width: 16,
                height: 16,
                thumbnail: false
            }],
            "one painting for both"
        );
        fake.answer_all();
        assert_eq!(first.try_recv().unwrap().as_deref(), Some(&[16u8][..]));
        assert_eq!(second.try_recv().unwrap().as_deref(), Some(&[16u8][..]));
        // kept: answered at once, nothing painted
        let third = ask(&icons, "t:md:16", 1.0);
        assert!(third.try_recv().unwrap().is_some());
        assert!(fake.jobs().is_empty());
        // another size, and a folder, are other icons
        let _ = ask(&icons, "t:md:16", 1.5);
        let _ = ask(&icons, "t:.folder:16", 1.0);
        let jobs = fake.jobs();
        assert_eq!(jobs[0].width, 24, "16 px at 150 %");
        assert_eq!(
            jobs[1].target,
            Target::Type {
                ext: String::new(),
                folder: true
            }
        );
    }

    #[test]
    fn the_types_icons_kept_are_bounded_and_the_least_recently_asked_goes() {
        let (fake, icons) = service();
        for i in 0..TYPES_KEPT {
            let _ = ask(&icons, &format!("t:x{i}:16"), 1.0);
            fake.answer_all();
        }
        // the first is asked again: it is the newest now
        let _ = ask(&icons, "t:x0:16", 1.0);
        assert!(fake.jobs().is_empty(), "kept");
        let _ = ask(&icons, "t:another:16", 1.0);
        fake.answer_all();
        // x1 went, x0 stayed
        let _ = ask(&icons, "t:x0:16", 1.0);
        assert!(fake.jobs().is_empty(), "x0 kept");
        let _ = ask(&icons, "t:x1:16", 1.0);
        assert_eq!(fake.jobs().len(), 1, "x1 painted again");
        assert!(lock(&icons.types).painted.len() <= TYPES_KEPT);
    }

    #[test]
    fn a_file_s_icon_and_thumbnail_are_painted_from_the_path_its_page_gave() {
        let (fake, icons) = service();
        icons.learn(&[
            (
                "f:00000000000000aa:16".into(),
                PathBuf::from(r"D:\x\setup.exe"),
            ),
            (
                "m:00000000000000bb:96x80".into(),
                PathBuf::from(r"D:\x\IMG.jpg"),
            ),
        ]);
        let _ = ask(&icons, "f:00000000000000aa:16", 2.0);
        let _ = ask(&icons, "m:00000000000000bb:96x80", 1.5);
        assert_eq!(
            fake.jobs(),
            vec![
                Job {
                    target: Target::File(PathBuf::from(r"D:\x\setup.exe")),
                    width: 32,
                    height: 32,
                    thumbnail: false
                },
                Job {
                    target: Target::File(PathBuf::from(r"D:\x\IMG.jpg")),
                    width: 144,
                    height: 120,
                    thumbnail: true
                },
            ]
        );
    }

    #[test]
    fn a_key_no_page_gave_or_no_key_at_all_has_no_picture() {
        let (fake, icons) = service();
        assert_eq!(
            ask(&icons, "f:00000000000000cc:16", 1.0).try_recv(),
            Ok(None)
        );
        assert_eq!(ask(&icons, "../../secret", 1.0).try_recv(), Ok(None));
        assert!(fake.jobs().is_empty());
    }

    #[test]
    fn a_navigation_drops_the_files_paintings_but_not_the_types() {
        let (fake, icons) = service();
        icons.learn(&[("f:00000000000000aa:16".into(), PathBuf::from(r"D:\x\a.exe"))]);
        let file = ask(&icons, "f:00000000000000aa:16", 1.0);
        let kind = ask(&icons, "t:txt:16", 1.0);
        icons.navigated();
        assert_eq!(*lock(&fake.cleared), 1);
        assert_eq!(
            file.try_recv(),
            Ok(None),
            "answered, so the view stops waiting"
        );
        fake.answer_all();
        assert!(
            kind.try_recv().unwrap().is_some(),
            "the type's icon still comes"
        );
    }

    #[test]
    fn a_type_s_icon_that_did_not_come_is_asked_again() {
        let (fake, icons) = service();
        let first = ask(&icons, "t:txt:16", 1.0);
        let jobs: Vec<_> = lock(&fake.jobs).drain(..).collect();
        for (_, done) in jobs {
            done(None);
        }
        assert_eq!(first.try_recv(), Ok(None));
        let _ = ask(&icons, "t:txt:16", 1.0);
        assert_eq!(fake.jobs().len(), 1, "painted again");
    }

    #[test]
    fn a_page_kept_by_the_view_still_finds_its_files() {
        let (fake, icons) = service();
        icons.learn(&[("f:0000000000000001:16".into(), PathBuf::from(r"D:\old.exe"))]);
        // more pages than a generation holds
        let many: Vec<_> = (0..PATHS_KEPT as u64)
            .map(|i| {
                (
                    format!("f:{:016x}:16", i + 100),
                    PathBuf::from(format!(r"D:\{i}.exe")),
                )
            })
            .collect();
        icons.learn(&many);
        let _ = ask(&icons, "f:0000000000000001:16", 1.0);
        assert_eq!(
            fake.jobs()[0].target,
            Target::File(PathBuf::from(r"D:\old.exe"))
        );
    }

    #[test]
    fn device_pixels() {
        assert_eq!(device_px(16, 1.0), 16);
        assert_eq!(device_px(16, 1.25), 20);
        assert_eq!(device_px(96, 3.0), 256, "at most 256");
        assert_eq!(device_px(16, f64::NAN), 16);
        assert_eq!(device_px(16, 0.0), 16);
    }
}
