//! What takes room in a folder, for an agent: Ctrl Maj U's measure, on a thread of its own, so that
//! a disk that no longer answers holds that thread and not the reply.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{Reply, SizedItem, SizesReply};
use hold_core::disk_tree::{DiskTree, TopEntry, UsageProgress};
use hold_core::listing::ListError;
use hold_core::messages;
use hold_core::ops::check::quoted;
use hold_core::path;
use hold_core::state::Env;

use super::ops::is_root;
use super::read::{Answer, LONGEST, MOST, STOPPED, STOPPING, absolute, unlisted};
use super::session::{BROKEN, Session};
use crate::disk_usage::measure;
use crate::ops::Looked;

/// How many levels of entries are given at most.
const DEEPEST: u32 = 3;

/// How often a request that waits looks whether its session is over.
const LOOK: Duration = Duration::from_millis(100);

const SILENT: &str = "Ce dossier ne répond pas.";

enum News {
    /// Nothing there could be looked at.
    Unseen(ListError),
    /// It is not to be measured.
    Refused(String),
    Progress(UsageProgress),
    /// Its tree, and whether its drive went away.
    Done(Box<DiskTree>, bool),
}

/// Measures the folder `given`, for `timeout_s` seconds at most.
pub(super) fn folder_sizes(
    session: &Session,
    env: &Env,
    given: &str,
    depth: u32,
    max: u32,
    timeout_s: u32,
) -> Answer {
    let dir = absolute(given)?;
    let sources = &session.agents.sources;
    let depth = depth.clamp(1, DEEPEST);
    let max = max.clamp(1, MOST) as usize;
    let mut until = Instant::now() + Duration::from_secs(timeout_s.clamp(1, LONGEST).into());

    let halt = Arc::new(AtomicBool::new(false));
    let (send, news) = mpsc::channel();
    let (source, ops) = (sources.find.clone(), sources.ops.clone());
    let (root, stop) = (dir.clone(), halt.clone());
    let started = std::thread::Builder::new()
        .name("hold-agent-sizes".into())
        .spawn(move || {
            // (here too: a disk already dead does not hold the reply)
            let refused = match ops.look(&root) {
                Err(e) => Some(News::Unseen(e)),
                Ok(there) => not_measured(&root, there).map(News::Refused),
            };
            if let Some(refused) = refused {
                let _ = send.send(refused);
                return;
            }
            source.lower_thread(source.spinning(&root));
            let stopped = || stop.load(Ordering::Relaxed);
            let (tree, gone) = measure(&*source, &root, &stopped, &mut |p| {
                let _ = send.send(News::Progress(p));
            });
            let _ = send.send(News::Done(Box::new(tree), gone));
        });
    if started.is_err() {
        return Err(BROKEN.into());
    }
    let mut last: Option<UsageProgress> = None;
    let mut timed_out = false;
    let tree = loop {
        let left = until.saturating_duration_since(Instant::now());
        match news.recv_timeout(left.min(LOOK)) {
            Ok(News::Unseen(e)) => return Err(unlisted(e, &dir, env)),
            Ok(News::Refused(why)) => return Err(why),
            Ok(News::Progress(p)) => last = Some(p),
            Ok(News::Done(_, true)) => {
                return Err(format!("{} n'est plus accessible.", quoted(&dir)));
            }
            Ok(News::Done(tree, false)) => break Some(tree),
            Err(RecvTimeoutError::Disconnected) => return Err(BROKEN.into()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if session.is_over() {
            halt.store(true, Ordering::Relaxed);
            return Err(STOPPED.into());
        }
        if Instant::now() >= until {
            if timed_out {
                break None;
            }
            timed_out = true;
            halt.store(true, Ordering::Relaxed);
            until = Instant::now() + STOPPING;
        }
    };
    let top = last.as_ref().map_or(&[][..], |p| &p.top);
    let mut reply = match (&tree, &last) {
        (Some(tree), _) => {
            let uncounted = tree.uncounted();
            if tree.is_empty() && uncounted.unreadable > 0 {
                return Err(format!("Windows ne laisse pas lire {}.", quoted(&dir)));
            }
            if tree.stopped() && last.is_none() {
                return Err(SILENT.into());
            }
            SizesReply {
                total: tree.size(0),
                files: tree.files(0).into(),
                items: listed(tree, &dir, top, depth),
                items_total: 0,
                // (it may have come to its end just before it was told to stop)
                timed_out: tree.stopped(),
                unreadable: uncounted.unreadable,
                online_only: uncounted.online_only,
            }
        }
        // (stuck in a folder: what it had said so far)
        (None, Some(p)) => SizesReply {
            total: top.iter().map(|e| e.size).sum(),
            files: p.files,
            items: top.iter().map(|e| of_top(&dir, e)).collect(),
            items_total: 0,
            timed_out: true,
            unreadable: p.uncounted.unreadable,
            online_only: p.uncounted.online_only,
        },
        (None, None) => return Err(SILENT.into()),
    };
    reply.items_total = reply.items.len() as u32;
    let by_size = |a: &SizedItem, b: &SizedItem| (b.size.cmp(&a.size)).then(a.path.cmp(&b.path));
    reply.items.sort_by(by_size);
    reply.items.truncate(max);
    Ok(Reply::Sizes(reply))
}

/// Why `dir`, which is `there`, is not measured: no folder, or one of WSL that holds the drives of
/// Windows.
pub(super) fn not_measured(dir: &Path, there: Looked) -> Option<String> {
    if !there.is_dir {
        return Some(messages::not_a_folder(&path::title(dir)));
    }
    let of_wsl = |at: &Path| path::is_wsl(at) && is_root(at);
    (of_wsl(dir) || of_wsl(&path::one_wsl(there.real))).then(|| {
        format!(
            "{} contient aussi les lecteurs de Windows : donnez un dossier plus précis de la distribution.",
            quoted(dir)
        )
    })
}

fn of_top(dir: &Path, e: &TopEntry) -> SizedItem {
    SizedItem {
        path: path::join(dir, &e.name).to_string_lossy().into_owned(),
        is_dir: e.dir,
        size: e.size,
        files: e.files,
        whole: e.done,
    }
}

/// The entries of `tree`, the folder `dir`, down to `depth` levels. `top` says which of the first
/// level a measure stopped had done: a folder below one is whole as it is, a file always.
fn listed(tree: &DiskTree, dir: &Path, top: &[TopEntry], depth: u32) -> Vec<SizedItem> {
    let mut items = Vec::new();
    let mut level: Vec<(u32, PathBuf, bool)> = Vec::new();
    for (k, i) in tree.children(0).enumerate() {
        let whole = !tree.stopped() || top.get(k).is_some_and(|e| e.done);
        level.push((i, path::join(dir, tree.name(i)), whole));
    }
    for deeper in (0..depth).rev() {
        let mut next = Vec::new();
        for (i, at, whole) in level {
            if deeper > 0 {
                let below = tree.children(i);
                next.extend(below.map(|c| (c, path::join(&at, tree.name(c)), whole)));
            }
            items.push(SizedItem {
                path: at.to_string_lossy().into_owned(),
                is_dir: tree.is_dir(i),
                size: tree.size(i),
                files: tree.files(i),
                whole: whole || !tree.is_dir(i),
            });
        }
        level = next;
    }
    items
}

#[cfg(test)]
mod tests {
    use hold_core::disk_tree::{Chunk, Listed, Uncounted};

    use super::*;

    fn entry(name: &str, size: u64, dir: bool) -> Listed {
        Listed {
            name: name.into(),
            size,
            dir,
        }
    }

    /// `D:\m`: `a` (`b` (`c` 7, `d` (`e` 1)), `f` 5), `z` 2.
    fn tree(stopped: bool) -> DiskTree {
        let chunks = vec![
            Chunk::new(1, 0, &[entry("a", 0, true), entry("z", 2, false)]),
            Chunk::new(3, 1, &[entry("b", 0, true), entry("f", 5, false)]),
            Chunk::new(5, 3, &[entry("c", 7, false), entry("d", 0, true)]),
            Chunk::new(7, 6, &[entry("e", 1, false)]),
        ];
        let none = Uncounted::default();
        DiskTree::assemble(Path::new(r"D:\m"), 8, chunks, none, stopped)
    }

    fn top(name: &str, done: bool) -> TopEntry {
        TopEntry {
            name: name.into(),
            size: 0,
            files: 0,
            dir: true,
            done,
        }
    }

    #[test]
    fn sizes_go_down_to_the_depth_asked() {
        let given = |depth| -> Vec<(String, u64)> {
            let items = listed(&tree(false), Path::new(r"D:\m"), &[], depth);
            assert!(items.iter().all(|i| i.whole));
            items.into_iter().map(|i| (i.path, i.size)).collect()
        };
        let at = |inner: &str, size| (format!(r"D:\m\{inner}"), size);
        assert_eq!(given(1), [at("a", 13), at("z", 2)]);
        let two = [at("a", 13), at("z", 2), at(r"a\b", 8), at(r"a\f", 5)];
        assert_eq!(given(2), two);
        assert_eq!(given(3).len(), 6, "e is on the fourth level");
    }

    #[test]
    fn below_a_folder_not_done_no_folder_is_whole() {
        let done = [top("a", false), top("z", true)];
        let items = listed(&tree(true), Path::new(r"D:\m"), &done, 2);
        let whole: Vec<_> = items.iter().map(|i| i.whole).collect();
        // (a, z, b, f: the size of a file is known at once)
        assert_eq!(whole, [false, true, false, true]);
    }
}
