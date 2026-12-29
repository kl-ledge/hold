//! Two folders compared for an agent, by Maj F2's comparison: only what differs is kept.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use hold_core::agents::protocol::{ComparedReply, DiffKind, Difference};
use hold_core::compare::{Line, Options, Side, Sign, Why};
use hold_core::path;
use hold_core::state::{CompareJob, Env, RemoteContents};

use super::lookups::{self, Found, Lookup};
use super::read::{Answer, STOPPED, absolute, unlisted};
use super::session::Session;
use super::sizes::not_measured;
use crate::compare::{Asker, Event, run_local};
use crate::duplicates::DupSource;
use crate::finder::is_online_only;

/// How many differences are kept; the others are only counted.
const KEPT: usize = 10_000;

/// What a comparison found so far.
#[derive(Default)]
pub(super) struct Compared {
    seen: u64,
    equal: u64,
    counts: BTreeMap<DiffKind, u64>,
    kept: Vec<Difference>,
    online: u64,
    links: u64,
    too_deep: u64,
    read: u64,
    contents: bool,
}

impl Compared {
    pub fn reply(&self, id: u64, running: bool, offset: usize, max: usize) -> ComparedReply {
        ComparedReply {
            id,
            running,
            seen: self.seen,
            // (those left unread are in neither count)
            equal: self.equal.saturating_sub(self.online),
            counts: self.counts.iter().map(|(kind, n)| (*kind, *n)).collect(),
            items: self.kept.iter().skip(offset).take(max).cloned().collect(),
            items_total: self.kept.len() as u32,
            online_only: self.online,
            links: self.links,
            too_deep: self.too_deep,
            read: self.read,
            contents: self.contents,
        }
    }

    fn add(&mut self, line: Line) {
        let Some(kind) = kind(&line) else {
            self.equal += u64::from(line.left.is_some_and(|f| !f.dir));
            return;
        };
        *self.counts.entry(kind).or_default() += 1;
        if self.kept.len() >= KEPT {
            return;
        }
        let dir = [&line.left, &line.right].into_iter().flatten();
        let is_dir = dir.clone().any(|f| f.dir);
        let Some(name) = dir.map(|f| &f.name).next() else {
            return;
        };
        let path = match line.folder.as_str() {
            "" => name.clone(),
            folder => format!(r"{folder}\{name}"),
        };
        self.kept.push(Difference { path, is_dir, kind });
    }
}

/// What tells the two sides of `line` apart; `None` for nothing.
fn kind(line: &Line) -> Option<DiffKind> {
    Some(match (line.why, line.base) {
        (Some(Why::ContentDiffers), _) => DiffKind::Contents,
        (Some(Why::KindDiffers), _) => DiffKind::FileAndFolder,
        (Some(Why::LinkDiffers), _) => DiffKind::OneLink,
        (Some(Why::Unreadable), _) => DiffKind::Unreadable,
        _ if line.right.is_none() => DiffKind::OnlyLeft,
        _ if line.left.is_none() => DiffKind::OnlyRight,
        (None, Sign::Right) => DiffKind::NewerLeft,
        (None, Sign::Left) => DiffKind::NewerRight,
        (None, Sign::Differs) => DiffKind::Size,
        (None, Sign::Equal | Sign::Bin | Sign::Nothing) => return None,
    })
}

/// The lookup, as the comparison asks it.
struct Asking<'a> {
    lookup: &'a Lookup,
    files: &'a dyn DupSource,
}

impl Asking<'_> {
    fn change(&self, change: impl FnOnce(&mut Compared)) {
        self.lookup.found(|found| {
            if let Found::Compared(c) = found {
                change(c);
            }
        });
    }
}

impl Asker for Asking<'_> {
    fn leaves(&self, file: &Path) -> io::Result<bool> {
        // (one that says nothing of itself could be only online: it is not opened)
        let facts = self.files.facts(file);
        let facts = facts.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(is_online_only(facts.attrs))
    }

    fn left_out(&self) {
        self.change(|c| c.online += 1);
    }

    fn read(&self, bytes: u64) {
        self.change(|c| c.read += bytes);
    }

    fn stopped(&self) -> bool {
        self.lookup.stopped()
    }
}

/// Compares the folders `left` and `right`.
pub(super) fn compare(
    session: &Session,
    env: Env,
    (left, right): (&str, &str),
    options: Options,
    most: (u32, u32),
) -> Answer {
    let job = CompareJob {
        token: 0,
        left: absolute(left)?,
        right: absolute(right)?,
        options,
        remote_contents: RemoteContents::Ask,
        date_chosen: true,
    };
    let sources = &session.agents.sources;
    let (dirs, ops) = (sources.dirs.clone(), sources.ops.clone());
    let (find, files) = (sources.find.clone(), sources.dups.clone());
    let work = move |lookup: &Lookup| {
        for dir in [&job.left, &job.right] {
            let there = ops.look(dir).map_err(|e| unlisted(e, dir, &env))?;
            if let Some(why) = not_measured(dir, there) {
                return Err(why);
            }
        }
        let real = |dir: &Path| path::one_wsl(ops.settled(dir).unwrap_or_else(|| dir.into()));
        if path::same(&real(&job.left), &real(&job.right)) {
            return Err("C'est deux fois le même dossier.".into());
        }
        find.lower_thread(find.spinning(&job.left) || find.spinning(&job.right));
        let files = &*files;
        let asking = Asking { lookup, files };
        let mut end = None;
        run_local(
            &*dirs,
            &job,
            &lookup.halt,
            &asking,
            &mut |event| match event {
                Event::Found { lines, seen } => asking.change(|c| {
                    c.seen = seen;
                    lines.into_iter().for_each(|line| c.add(line));
                }),
                Event::Done(how) => end = Some(how),
                Event::MinuteDates(_) | Event::Progress(_) => {}
            },
        );
        let end = end.unwrap_or_default();
        if let Some((side, error)) = end.unreadable_root {
            let dir = match side {
                Side::Left => &job.left,
                Side::Right => &job.right,
            };
            return Err(unlisted(error, dir, &env));
        }
        if end.cancelled {
            return Err(STOPPED.into());
        }
        asking.change(|c| {
            (c.links, c.too_deep) = (end.links_not_entered as u64, end.too_deep as u64);
        });
        Ok(())
    };
    let nothing = Found::Compared(Compared {
        contents: options.contents,
        ..Compared::default()
    });
    lookups::start(session, nothing, most, work)
}
