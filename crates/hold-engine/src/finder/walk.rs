// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/search.rs at 00303a5, adapted for Hold.

//! The walk of the folders searched: in parallel on a pool of its own whose threads lower
//! their priority (one thread on a spinning disk), the results handed to the coordinator by
//! batches of [`BATCH`]. Links and junctions are listed, never followed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use hold_core::entry::Entry;
use hold_core::format::LocalOffset;
use hold_core::path;
use hold_core::search::{Advanced, ContentMatcher, fold};

use super::content::{self, Outcome};
use super::{BATCH, FindSkip, FindSource, Found, Progress, is_online_only, lock};

/// What the walk's threads share with the coordinator.
pub(super) struct Shared {
    source: Arc<dyn FindSource>,
    rule: Advanced,
    /// The content rule, compiled once for every file and thread.
    content: Option<ContentMatcher>,
    /// The oldest date that passes « Modifié », computed once.
    since_ms: Option<i64>,
    /// The user's stop.
    cancel: Arc<AtomicBool>,
    /// The coordinator's: it no longer wants anything.
    halt: AtomicBool,
    read: AtomicU64,
    online: AtomicU64,
    refused: AtomicU64,
    at: Mutex<PathBuf>,
    slow: Mutex<Vec<PathBuf>>,
    /// A flat view's reading: the hidden files read whatever the rule says (the list shows
    /// them or not), the hidden folders only when it shows them.
    flat: bool,
    /// A folder asked for could not be listed.
    unread: AtomicBool,
    /// The folders listed.
    dirs: AtomicU64,
    /// The folders that could not be listed, and why (not those gone since).
    unreadable: Mutex<Vec<(PathBuf, FindSkip)>>,
    /// Taken when the walk ends: the coordinator then knows it.
    tx: Mutex<Option<Sender<Vec<Found>>>>,
}

impl Shared {
    pub(super) fn new(
        source: Arc<dyn FindSource>,
        rule: Advanced,
        tz: &dyn LocalOffset,
        content: Option<ContentMatcher>,
        cancel: Arc<AtomicBool>,
        flat: bool,
        tx: Sender<Vec<Found>>,
    ) -> Shared {
        let since_ms = rule.modified.map(|d| d.since_ms(source.now_ms(), tz));
        Shared {
            source,
            rule,
            content,
            since_ms,
            cancel,
            halt: AtomicBool::new(false),
            read: AtomicU64::new(0),
            online: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            at: Mutex::new(PathBuf::new()),
            slow: Mutex::new(Vec::new()),
            flat,
            unread: AtomicBool::new(false),
            dirs: AtomicU64::new(0),
            unreadable: Mutex::new(Vec::new()),
            tx: Mutex::new(Some(tx)),
        }
    }

    pub(super) fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || self.halt.load(Ordering::Relaxed)
    }

    pub(super) fn halt(&self) {
        self.halt.store(true, Ordering::Relaxed);
    }

    /// The counters now, `found` being what the coordinator sent.
    pub(super) fn progress(&self, found: u64) -> Progress {
        Progress {
            read: self.read.load(Ordering::Relaxed),
            found,
            at: lock(&self.at).clone(),
            online: self.online.load(Ordering::Relaxed),
            refused: self.refused.load(Ordering::Relaxed),
            dirs: self.dirs.load(Ordering::Relaxed),
        }
    }

    /// The folders that could not be listed, in the order met.
    pub(super) fn unreadable(&self) -> Vec<(PathBuf, FindSkip)> {
        lock(&self.unreadable).clone()
    }

    pub(super) fn slow(&self) -> Vec<PathBuf> {
        lock(&self.slow).clone()
    }

    pub(super) fn unread(&self) -> bool {
        self.unread.load(Ordering::Relaxed)
    }

    fn send(&self, batch: Vec<Found>) {
        if !batch.is_empty()
            && !self.stopped()
            && let Some(tx) = lock(&self.tx).as_ref()
        {
            let _ = tx.send(batch);
        }
    }

    fn count(&self, skip: FindSkip) {
        match skip {
            FindSkip::OnlineOnly => self.online.fetch_add(1, Ordering::Relaxed),
            FindSkip::Refused | FindSkip::Locked => self.refused.fetch_add(1, Ordering::Relaxed),
            FindSkip::Gone => 0,
        };
    }

    /// Whether `name` (at `path`) passes « Rechercher »: every name passes an empty one.
    pub(super) fn named(&self, name: &str, path: &Path) -> bool {
        let q = &self.rule.name;
        (q.is_empty() || q.matches_name(&fold(name)))
            && (!q.needs_path() || q.matches_path(&fold(&path.to_string_lossy())))
    }

    /// Whether `e` passes « Taille » (files only: a folder never does when it is set) and
    /// « Modifié ».
    pub(super) fn sized_and_dated(&self, e: &Entry) -> bool {
        let sized = match self.rule.size {
            Some(rule) => !e.is_dir() && rule.matches(e.size),
            None => true,
        };
        sized && self.since_ms.is_none_or(|since| e.modified_ms >= since)
    }

    /// Whether a folder can be a result: « Dossiers aussi », and no content nor size asked.
    pub(super) fn folders_found(&self) -> bool {
        self.rule.folders && self.rule.content.is_none() && self.rule.size.is_none()
    }

    pub(super) fn rule(&self) -> &Advanced {
        &self.rule
    }
}

/// The folders to walk: each once, and, `subfolders` asked, none under another one already
/// walked with its subfolders. Compared without case, as Windows does (`C:\A` is `c:\a`).
pub(super) fn roots(paths: &[PathBuf], subfolders: bool) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for p in paths {
        if !roots.iter().any(|r| path::same(r, p)) {
            roots.push(p.clone());
        }
    }
    if subfolders {
        let all = roots.clone();
        roots.retain(|r| !all.iter().any(|o| !path::same(o, r) && under(o, r)));
    }
    roots
}

/// Whether `path` is `top` or under it; a path that is no Windows path (the tests' `/d`) by
/// its components.
fn under(top: &Path, path: &Path) -> bool {
    path::below(top, path).is_some() || path.starts_with(top)
}

/// Walks `roots` (blocking) until done or [`Shared::stopped`], then lets the coordinator know.
pub(super) fn run(sh: &Arc<Shared>, roots: Vec<PathBuf>) {
    sh.source.lower_thread(false);
    walk_all(sh, roots);
    lock(&sh.tx).take();
}

fn walk_all(sh: &Arc<Shared>, roots: Vec<PathBuf>) {
    for root in roots {
        if sh.stopped() {
            return;
        }
        let spinning = sh.source.spinning(&root);
        let threads = if spinning {
            1
        } else {
            std::thread::available_parallelism().map_or(4, |n| n.get().clamp(4, 8))
        };
        let source = sh.source.clone();
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("hold-find-{i}"))
            .start_handler(move |_| source.lower_thread(spinning))
            .build();
        let sh = &**sh;
        match pool {
            Ok(p) => p.scope(|sc| walk(sc, sh, root, true)),
            // (no thread to be had: rayon's own, their priority left alone)
            Err(_) => rayon::scope(|sc| walk(sc, sh, root, true)),
        }
    }
}

/// Walks `dir`; `asked`, it is one of the folders asked for, not one under them.
fn walk<'s>(sc: &rayon::Scope<'s>, sh: &'s Shared, dir: PathBuf, asked: bool) {
    if sh.stopped() {
        return;
    }
    *lock(&sh.at) = dir.clone();
    // (a folder that cannot be listed is left out, as the index does: not a refused file)
    let entries = match sh.source.list(&dir) {
        Ok(entries) => entries,
        Err(why) => {
            if asked {
                sh.unread.store(true, Ordering::Relaxed);
            }
            if why != FindSkip::Gone {
                lock(&sh.unreadable).push((dir, why));
            }
            return;
        }
    };
    sh.dirs.fetch_add(1, Ordering::Relaxed);
    let rule = sh.rule();
    let mut batch = Vec::new();
    let mut subdirs = Vec::new();
    for e in entries {
        if sh.stopped() {
            return;
        }
        if e.is_hidden() && !rule.hidden && !(sh.flat && !e.is_dir()) {
            continue;
        }
        let path = dir.join(&*e.name);
        if e.is_dir() {
            if rule.subfolders && !e.link {
                subdirs.push(path.clone());
            }
            if sh.folders_found() && sh.named(&e.name, &path) && sh.sized_and_dated(&e) {
                batch.push(Found {
                    path,
                    entry: e,
                    inside: None,
                });
            }
        } else {
            file(sh, path, e, &mut batch);
        }
        if batch.len() >= BATCH {
            sh.send(std::mem::take(&mut batch));
        }
    }
    sh.send(batch);
    for sub in subdirs {
        sc.spawn(move |sc| walk(sc, sh, sub, false));
    }
}

/// One file, the cheapest first: its name, its size and date, its content; then the members
/// of an archive.
fn file(sh: &Shared, path: PathBuf, e: Entry, batch: &mut Vec<Found>) {
    sh.read.fetch_add(1, Ordering::Relaxed);
    let rule = sh.rule();
    let online = is_online_only(e.attrs);
    if rule.in_archives && rule.content.is_none() && !e.link {
        if online {
            // (by its name only: its first bytes would download it)
            if hold_archive::is_supported(&path) {
                sh.count(FindSkip::OnlineOnly);
            }
        } else {
            super::archives::search(sh, &path, batch);
        }
    }
    if !sh.named(&e.name, &path) || !sh.sized_and_dated(&e) {
        return;
    }
    let Some(content) = &sh.content else {
        batch.push(Found {
            path,
            entry: e,
            inside: None,
        });
        return;
    };
    if e.link {
        // (its content may be out of the folder searched)
        return;
    }
    if online {
        sh.count(FindSkip::OnlineOnly);
        return;
    }
    match content::search(&*sh.source, &path, content, &|| sh.stopped()) {
        Outcome::Found => batch.push(Found {
            path,
            entry: e,
            inside: None,
        }),
        Outcome::Slow => lock(&sh.slow).push(path),
        Outcome::Skipped(skip) => sh.count(skip),
        Outcome::Absent | Outcome::Cancelled => {}
    }
}

impl Shared {
    pub(super) fn source(&self) -> &dyn FindSource {
        &*self.source
    }

    pub(super) fn count_skip(&self, skip: FindSkip) {
        self.count(skip);
    }
}
