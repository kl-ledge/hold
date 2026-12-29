//! The answers to the requests, each on its request's thread: it may block on the disk, and
//! gives up when its session is over.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{FilesReply, FolderReply, Item, NamesReply, Reply, Request};
use hold_core::compare;
use hold_core::entry::Entry;
use hold_core::listing::{ListError, TabId};
use hold_core::messages;
use hold_core::open_request::OpenRequest;
use hold_core::path;
use hold_core::search::{Advanced, DateRule, Places, Query, messages as search_messages};
use hold_core::sort::SortSpec;
use hold_core::state::{Core, Effects, Env};

use super::session::{BROKEN, Session, failed};
use super::sizes::folder_sizes;
use super::{compares, doubles, lookups, ops, syncs};
use crate::finder::{FindEnd, FindSink, Found, Progress};
use crate::lister::BATCH;

/// The most entries of a reply.
pub(super) const MOST: u32 = 1000;

/// The longest an advanced search lasts, in seconds.
pub(super) const LONGEST: u32 = 60;

/// How long a search told to stop has to say what it found.
pub(super) const STOPPING: Duration = Duration::from_secs(2);

/// How long a request waits for the drives to be known: a Hold started for it reads them as it
/// starts.
#[cfg(not(test))]
const DRIVES: Duration = Duration::from_secs(5);
#[cfg(test)]
const DRIVES: Duration = Duration::from_millis(50);

pub(super) const CLOSING: &str = "Hold se ferme.";
const STARTING: &str = "Hold démarre : les lecteurs ne sont pas encore connus, réessayez.";
pub(super) const STOPPED: &str = "La demande a été arrêtée.";
const NOT_STARTED: &str = "La recherche n'a pas pu démarrer.";

pub(super) type Answer = Result<Reply, String>;

/// The reply to `request`; what was not carried out says why, in French.
pub(super) fn answer(session: &Session, request: Request) -> Reply {
    let answer = match session.agents.hub.read(Core::env) {
        None => Err(CLOSING.to_string()),
        Some(env) => match request {
            Request::Status => status(session),
            Request::ListFolder {
                path,
                offset,
                limit,
                sort,
            } => list_folder(session, &env, &path, offset, limit, sort),
            Request::SearchNames {
                text,
                under,
                hidden,
                max,
            } => search_names(session, &text, under.as_deref(), hidden, max),
            Request::SearchFiles {
                rule,
                max,
                timeout_s,
            } => search_files(session, env, rule, max, timeout_s),
            Request::FolderSizes {
                path,
                depth,
                max,
                timeout_s,
            } => folder_sizes(session, &env, &path, depth, max, timeout_s),
            Request::Compare {
                left,
                right,
                subfolders,
                contents,
                ignore_date,
                max,
                wait_s,
            } => {
                let options = compare::Options {
                    subfolders,
                    contents,
                    ignore_date,
                    file_links: true,
                    ..compare::Options::default()
                };
                compares::compare(session, env, (&left, &right), options, (max, wait_s))
            }
            Request::Sync {
                left,
                right,
                mode,
                contents,
                max,
                wait_s,
            } => {
                let both = (&*left, &*right);
                syncs::sync(session, &env, both, mode, contents, (max, wait_s))
            }
            Request::Duplicates {
                path,
                min,
                max,
                wait_s,
            } => doubles::duplicates(session, env, &path, min, (max, wait_s)),
            Request::Lookup {
                id,
                about,
                offset,
                max,
                wait_s,
            } => lookups::follow(session, id, about, offset, (max, wait_s))
                .and_then(|reply| syncs::asked(session, &env, reply)),
            Request::StopLookup { id, about } => lookups::stop(session, id, about),
            Request::Show { path } => show(session, &path),
            acts => ops::answer(session, &env, acts),
        },
    };
    answer.unwrap_or_else(failed)
}

/// The path an agent gave, tidied.
pub(super) fn absolute(given: &str) -> Result<PathBuf, String> {
    path::clean(given).ok_or_else(|| {
        format!(r"Il faut un chemin complet, comme C:\Projets : « {given} » n'en est pas un.")
    })
}

/// Waits until the drives are known, [`DRIVES`] at most.
fn wait_for_drives(session: &Session) {
    let until = Instant::now() + DRIVES;
    let unknown = |core: &Core| !core.drives_known();
    while session.agents.hub.read(unknown) == Some(true)
        && !session.is_over()
        && Instant::now() < until
    {
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn status(session: &Session) -> Answer {
    wait_for_drives(session);
    let status = session.agents.hub.read(Core::agent_status);
    status.map(Reply::Status).ok_or_else(|| CLOSING.into())
}

/// Every entry is listed, the hidden ones too.
fn list_folder(
    session: &Session,
    env: &Env,
    given: &str,
    offset: u32,
    limit: u32,
    sort: SortSpec,
) -> Answer {
    let dir = absolute(given)?;
    let mut entries = Vec::new();
    let cancelled = || session.is_over();
    let dirs = &session.agents.sources.dirs;
    dirs.list(&dir, BATCH, &cancelled, &mut |some| entries.extend(some))
        .map_err(|e| unlisted(e, &dir, env))?;
    let mut order: Vec<u32> = (0..entries.len() as u32).collect();
    sort.sort_indices(&entries, &mut order);
    let page = order.iter().skip(offset as usize);
    let items = page.take(limit.clamp(1, MOST) as usize).map(|&i| {
        let e = &entries[i as usize];
        item(path::join(&dir, &e.name), e)
    });
    Ok(Reply::Folder(FolderReply {
        items: items.collect(),
        total: order.len() as u32,
    }))
}

pub(super) fn unlisted(error: ListError, dir: &Path, env: &Env) -> String {
    match (error, path::file_name(dir)) {
        (ListError::NotADirectory, Some(name)) => messages::not_a_folder(name),
        _ => messages::list_failed(error, dir, &*env.os_message)
            .map_or_else(|| STOPPED.into(), |alert| alert.text()),
    }
}

/// The drives a search of the index leaves out ([`Core::agent_not_indexed`]). Refused while they
/// are not known: its empty answer would pass for a whole one.
fn left_out(session: &Session, under: Option<&Path>) -> Result<Vec<String>, String> {
    let read = |core: &Core| core.agent_not_indexed(under);
    let left_out = session.agents.hub.read(read).ok_or(CLOSING)?;
    left_out.ok_or_else(|| STARTING.into())
}

fn search_names(
    session: &Session,
    text: &str,
    under: Option<&str>,
    hidden: bool,
    max: u32,
) -> Answer {
    let agents = &session.agents;
    let under = under.map(absolute).transpose()?;
    wait_for_drives(session);
    // (before the search: a drive ready meanwhile is said left out rather than whole)
    let not_indexed = left_out(session, under.as_deref())?;
    let max = max.clamp(1, MOST) as usize;
    let query = Query::parse(text);
    // one more than given, to know there are more
    let index = &agents.sources.index;
    let hits = index.find(
        &query,
        under.as_deref(),
        hidden,
        true,
        max + 1,
        &session.over,
    );
    let hits = match (hits, &under) {
        (Some(hits), _) => hits,
        (None, _) if session.is_over() => return Err(STOPPED.into()),
        (None, Some(_)) if !not_indexed.is_empty() => Vec::new(),
        (None, Some(folder)) => {
            return Err(format!(
                "Ce dossier n'est pas dans l'index des noms : {}",
                folder.to_string_lossy()
            ));
        }
        (None, None) => return Err(NOT_STARTED.into()),
    };
    let truncated = hits.len() > max;
    let items = hits.into_iter().take(max).map(|hit| Item {
        name: name_of(&hit.path),
        path: hit.path.to_string_lossy().into_owned(),
        is_dir: hit.is_dir,
        size: None,
        modified_ms: None,
        hidden: None,
    });
    Ok(Reply::Names(NamesReply {
        items: items.collect(),
        truncated,
        not_indexed,
    }))
}

/// What a search tells the thread that waits for it.
enum News {
    Found(Vec<Found>),
    Ended(FindEnd),
}

struct ToRequest(Sender<News>);

impl FindSink for ToRequest {
    fn found(&self, _: TabId, _: u64, batch: Vec<Found>) {
        let _ = self.0.send(News::Found(batch));
    }

    fn progress(&self, _: TabId, _: u64, _: Progress) {}

    fn ended(&self, _: TabId, _: u64, end: FindEnd) {
        let _ = self.0.send(News::Ended(end));
    }
}

fn search_files(
    session: &Session,
    env: Env,
    mut rule: Advanced,
    max: u32,
    timeout_s: u32,
) -> Answer {
    rule.check()?;
    if matches!(rule.modified, Some(DateRule::Last { count: 0, .. })) {
        return Err(search_messages::COUNT_INVALID.into());
    }
    let agents = &session.agents;
    let mut unread = false;
    match &mut rule.places {
        Places::Folders(folders) => {
            for folder in folders {
                *folder = absolute(&folder.to_string_lossy())?;
            }
        }
        // (the drives left out are not searched)
        Places::Indexed => unread = !left_out(session, None)?.is_empty(),
    }
    let max = max.clamp(1, MOST) as usize;
    let given = Duration::from_secs(timeout_s.clamp(1, LONGEST).into());

    let search = agents.new_search();
    let (send, news) = mpsc::channel();
    let mut until = Instant::now() + given;
    let sink = Arc::new(ToRequest(send));
    agents.finder.start(search, 0, rule, env.tz, sink);
    session.searching(search);
    let mut found = Vec::new();
    let (mut stopping, mut timed_out) = (false, false);
    let end = loop {
        match news.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(News::Found(batch)) => found.extend(batch),
            Ok(News::Ended(end)) => break Some(end),
            Err(RecvTimeoutError::Timeout) if stopping => break None,
            Err(RecvTimeoutError::Timeout) => timed_out = true,
            // (its thread panicked)
            Err(RecvTimeoutError::Disconnected) => {
                session.searched(search);
                return Err(BROKEN.into());
            }
        }
        if !stopping && (timed_out || found.len() > max) {
            stopping = true;
            agents.finder.stop(search);
            until = Instant::now() + STOPPING;
        }
    };
    session.searched(search);

    let mut by_index = false;
    if let Some(end) = end {
        if let Some(error) = end.rule_error {
            return Err(search_messages::content_error(error).into());
        }
        if end.stopped && !stopping {
            let why = if session.is_over() {
                STOPPED
            } else {
                NOT_STARTED
            };
            return Err(why.into());
        }
        // (it may have come to its end just before it was told to stop)
        timed_out &= end.stopped;
        by_index = end.by_index;
        unread |= end.unread || end.refused > 0 || end.online > 0 || !end.slow.is_empty();
    }
    let truncated = found.len() > max;
    let items = found.into_iter().take(max).map(|f| {
        let whole = match &f.inside {
            Some(inside) => path::join(&f.path, &inside.replace('/', r"\")),
            None => f.path,
        };
        let mut item = item(whole, &f.entry);
        if by_index {
            item.size = None;
        }
        item
    });
    Ok(Reply::Files(FilesReply {
        items: items.collect(),
        truncated,
        timed_out,
        unread,
    }))
}

fn show(session: &Session, given: &str) -> Answer {
    let agents = &session.agents;
    let path = absolute(given)?;
    let text = path.to_string_lossy().into_owned();
    let request = if agents.hub.is_dir(&path).ok_or(CLOSING)? {
        OpenRequest::Folder(text)
    } else {
        OpenRequest::Select(text)
    };
    open(session, request)
}

/// Does `request` in the window, as a launch of `hold.exe` does, then brings the window to the
/// front.
///
/// Nothing the person sees moves once the agent left or its access was turned off, however long the
/// disk took to say what is there.
pub(super) fn open(session: &Session, request: OpenRequest) -> Answer {
    let (agents, agent) = (&session.agents, session.agent.ok_or(CLOSING)?);
    if session.is_over() {
        return Err(STOPPED.into());
    }
    let opened = move |core: &mut Core| match core.agent_is_in(agent) {
        true => {
            // (a hidden Hold this brings to the front: no news page over what is shown)
            core.whats_new_wait();
            (true, core.open_request(request))
        }
        false => (false, Effects::default()),
    };
    let opened = agents.hub.intent_wait(opened).ok_or(CLOSING)?;
    if !opened || session.is_over() {
        return Err(STOPPED.into());
    }
    (agents.sources.front)();
    Ok(Reply::Done)
}

fn item(path: PathBuf, entry: &Entry) -> Item {
    Item {
        name: name_of(&path),
        path: path.to_string_lossy().into_owned(),
        is_dir: entry.is_dir(),
        size: (!entry.is_dir()).then_some(entry.size),
        modified_ms: (entry.modified_ms != 0).then_some(entry.modified_ms),
        hidden: Some(entry.is_hidden() || entry.is_system()),
    }
}

fn name_of(path: &Path) -> String {
    let name = path::file_name(path).map(String::from);
    name.unwrap_or_else(|| path.to_string_lossy().into_owned())
}
