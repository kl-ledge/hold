//! Two folders made alike for an agent: compared as a lookup, then asked to the person as one
//! operation, once the request that follows the lookup finds it over.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use hold_core::agents::protocol::{AsideWhy, LookupKind, Reply, SyncMode, SyncReply};
use hold_core::compare::{Options, Side};
use hold_core::ops::OpId;
use hold_core::ops::check::quoted;
use hold_core::path;
use hold_core::state::{AgentSync, CompareJob, Env, RemoteContents};

use super::lookups::{self, Found, Lookup};
use super::ops::{Asked, on_network};
use super::read::{Answer, STOPPED, absolute, unlisted};
use super::session::Session;
use super::sizes::not_measured;
use crate::compare::{Asker, Event, run_local};
use crate::disk_usage::measure;
use crate::duplicates::DupSource;
use crate::finder::is_online_only;
use crate::ops::{BinRefusal, OpSource};

/// The most copies of a synchronisation, and the most items replaced or thrown away: the person is
/// shown all of these.
const COPIES: usize = 10_000;
const LOST: usize = 1_000;

/// Where a synchronisation is.
#[derive(Default)]
enum Stage {
    /// The folders are being compared.
    #[default]
    Comparing,
    /// What to ask is known.
    Ready(Box<AgentSync>),
    /// It is being asked.
    Asking,
    Asked(OpId),
    Nothing,
}

/// What a synchronisation found so far.
#[derive(Default)]
pub(super) struct Synced {
    stage: Stage,
    said: SyncReply,
}

impl Synced {
    pub fn reply(&self, id: u64, running: bool, max: usize) -> SyncReply {
        let asked = match self.stage {
            Stage::Asked(op) => Some(op),
            _ => None,
        };
        SyncReply {
            id,
            // (another request is asking)
            running: running || matches!(self.stage, Stage::Asking),
            asked,
            aside: self.said.aside.iter().take(max).cloned().collect(),
            ..self.said.clone()
        }
    }
}

struct Asking<'a> {
    lookup: &'a Lookup,
    files: &'a dyn DupSource,
}

impl Asking<'_> {
    fn change(&self, change: impl FnOnce(&mut Synced)) {
        self.lookup.found(|found| {
            if let Found::Synced(s) = found {
                change(s);
            }
        });
    }
}

impl Asker for Asking<'_> {
    fn leaves(&self, file: &Path) -> io::Result<bool> {
        let facts = self.files.facts(file);
        let facts = facts.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(is_online_only(facts.attrs))
    }

    fn left_out(&self) {
        self.change(|s| s.said.online_only += 1);
    }

    fn read(&self, _: u64) {}

    fn stopped(&self) -> bool {
        self.lookup.stopped()
    }
}

/// Those of `going` that the recycle bin never takes; and those it might not keep, with all it holds
/// already. Each kind is judged without the other: what never goes there takes no room in it.
pub(crate) fn bin_verdict(
    ops: &dyn OpSource,
    mut going: Vec<PathBuf>,
    stop: &dyn Fn() -> bool,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    if going.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let refused = ops.not_for_bin(&going, stop).into_iter();
    let never: Vec<PathBuf> = (refused.filter(|(_, why)| *why == BinRefusal::Never))
        .map(|(p, _)| p)
        .collect();
    let keys: HashSet<String> = never.iter().map(|p| path::key(p)).collect();
    going.retain(|p| !keys.contains(&path::key(p)));
    if going.is_empty() {
        return (never, Vec::new());
    }
    let unsure = ops.not_for_bin(&going, stop);
    (never, unsure.into_iter().map(|(p, _)| p).collect())
}

/// Whether `inner` is `outer` or in it, one of them by a share: a path does not say it there, only the
/// numbers of the folders do.
fn inside_by_share(ops: &dyn OpSource, outer: &Path, inner: &Path) -> bool {
    if !(on_network(outer) || on_network(inner)) || path::root(outer) == path::root(inner) {
        return false;
    }
    let number = |p: &Path| ops.identity(p).and_then(|s| s.id);
    let Some(outer) = number(outer) else {
        return false;
    };
    let mut at = Some(inner.to_path_buf());
    while let Some(dir) = at {
        if number(&dir) == Some(outer) {
            return true;
        }
        at = path::parent(&dir);
    }
    false
}

/// Compares `left` and `right`, then asks the person to allow what `mode` makes of them.
pub(super) fn sync(
    session: &Session,
    env: &Env,
    (left, right): (&str, &str),
    mode: SyncMode,
    contents: bool,
    most: (u32, u32),
) -> Answer {
    let job = CompareJob {
        token: 0,
        left: absolute(left)?,
        right: absolute(right)?,
        options: Options {
            contents,
            file_links: true,
            ..Options::default()
        },
        remote_contents: RemoteContents::Ask,
        date_chosen: true,
    };
    let sources = &session.agents.sources;
    let (dirs, ops) = (sources.dirs.clone(), sources.ops.clone());
    let (find, files) = (sources.find.clone(), sources.dups.clone());
    let its_env = env.clone();
    let work = move |lookup: &Lookup| {
        for dir in [&job.left, &job.right] {
            let there = ops.look(dir).map_err(|e| unlisted(e, dir, &its_env))?;
            if let Some(why) = not_measured(dir, there) {
                return Err(why);
            }
        }
        let real = |dir: &Path| path::one_wsl(ops.settled(dir).unwrap_or_else(|| dir.into()));
        let (real_left, real_right) = (real(&job.left), real(&job.right));
        if path::same(&real_left, &real_right) {
            return Err("C'est deux fois le même dossier.".into());
        }
        if path::below(&real_left, &real_right).is_some()
            || path::below(&real_right, &real_left).is_some()
            || inside_by_share(&*ops, &real_left, &real_right)
            || inside_by_share(&*ops, &real_right, &real_left)
        {
            return Err("L'un des deux dossiers est dans l'autre.".into());
        }
        find.lower_thread(find.spinning(&job.left) || find.spinning(&job.right));
        let files = &*files;
        let asking = Asking { lookup, files };
        let mut plan = AgentSync::new(job.left.clone(), job.right.clone(), mode);
        let mut end = None;
        run_local(
            &*dirs,
            &job,
            &lookup.halt,
            &asking,
            &mut |event| match event {
                Event::Found { lines, seen } => {
                    asking.change(|s| s.said.seen = seen);
                    lines.iter().for_each(|line| plan.add(line));
                }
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
            return Err(unlisted(error, dir, &its_env));
        }
        if end.cancelled || lookup.stopped() {
            return Err(STOPPED.into());
        }

        // (before the disk is asked about each)
        let lost = plan.replaced().count() + plan.bin.len();
        if plan.copies().count() > COPIES || lost > LOST {
            return Err(format!(
                "C'est trop pour une seule question : {COPIES} copies, et {LOST} éléments remplacés ou mis à la corbeille au plus. Donnez des sous-dossiers, ou la personne peut le faire dans Hold, par « Comparer les dossiers »."
            ));
        }

        // a folder of another case is another folder there: nothing is made nor thrown away by it
        let mut known: HashMap<PathBuf, bool> = HashMap::new();
        let by_case = path::is_wsl(&real_left) || path::is_wsl(&real_right);
        let mut there = |dir: Option<PathBuf>| {
            let Some(dir) = dir.filter(|_| by_case) else {
                return true;
            };
            let look = |dir: &PathBuf| ops.look(dir).is_ok_and(|l| l.is_dir);
            *known.entry(dir).or_insert_with_key(look)
        };
        plan.hold_copies(|copy| {
            let dirs = [Some(copy.dest().into()), path::parent(&copy.source().path)];
            // (and a file of another case, another file)
            let old = copy.replaces().and_then(|p| path::file_name(p));
            let renamed = by_case && old.is_some_and(|old| old != copy.source().name);
            let case = renamed || !dirs.into_iter().all(&mut there);
            case.then_some(AsideWhy::OtherCase)
        });
        plan.hold_bin(|item| {
            let case = !there(path::parent(item.path()));
            case.then_some(AsideWhy::OtherCase)
        });

        // what a folder holds, and why an item is to be left: a copy would download what is only online, and
        // the bin of a disk may not keep it
        let holds = |at: &Path, is_dir: bool| -> Result<Option<(u64, u64)>, AsideWhy> {
            if !is_dir {
                let facts = files.facts(at).ok_or(AsideWhy::Unreadable)?;
                return match is_online_only(facts.attrs) {
                    true => Err(AsideWhy::Online),
                    false => Ok(None),
                };
            }
            if lookup.stopped() {
                return Ok(None);
            }
            let (tree, gone) = measure(&*find, at, &|| lookup.stopped(), &mut |_| {});
            let uncounted = tree.uncounted();
            match (uncounted.online_only, uncounted.unreadable) {
                _ if gone => Err(AsideWhy::Unreadable),
                (0, 0) => Ok(Some((tree.files(0).into(), tree.size(0)))),
                (0, _) => Err(AsideWhy::Unreadable),
                _ => Err(AsideWhy::Online),
            }
        };
        plan.hold_copies(|copy| {
            if let Some(Err(why)) = copy.replaces().map(|old| holds(old, false)) {
                return Some(why);
            }
            match holds(&copy.source().path, copy.source().is_dir) {
                Ok(within) => {
                    if let Some((files, bytes)) = within {
                        copy.measured(files, bytes);
                    }
                    None
                }
                Err(why) => Some(why),
            }
        });
        plan.hold_bin(|item| match holds(item.path(), item.is_dir()) {
            Ok(within) => {
                if let Some((files, bytes)) = within {
                    item.measured(files, bytes);
                }
                None
            }
            Err(why) => Some(why),
        });

        let keys = |all: &[PathBuf]| all.iter().map(|p| path::key(p)).collect::<HashSet<_>>();
        let replaced: Vec<PathBuf> = plan.replaced().cloned().collect();
        let mut going: Vec<PathBuf> = plan.bin.iter().map(|b| b.path().clone()).collect();
        going.extend(replaced.iter().cloned());
        let (never, unsure) = bin_verdict(&*ops, going, &|| lookup.stopped());
        let (never, unsure) = (keys(&never), keys(&unsure));
        plan.hold_bin(|item| {
            let key = path::key(item.path());
            (never.contains(&key) || unsure.contains(&key)).then_some(AsideWhy::NoBin)
        });
        // (where the bin is only full, Windows would make room in it with what the person threw away)
        plan.hold_copies(|copy| {
            let old = copy.replaces().map(|p| path::key(p))?;
            unsure.contains(&old).then_some(AsideWhy::NoBin)
        });
        let replaced: Vec<PathBuf> = plan.replaced().cloned().collect();
        plan.erased = (replaced.iter().filter(|p| never.contains(&path::key(p))))
            .cloned()
            .collect();
        // (what is told once stopped is nothing to go by)
        if lookup.stopped() {
            return Err(STOPPED.into());
        }
        asking.change(|s| {
            let (right, left) = (
                AgentSync::amount(&plan.to_right),
                AgentSync::amount(&plan.to_left),
            );
            s.said = SyncReply {
                to_right: right.0,
                to_left: left.0,
                bytes: right.1 + left.1,
                replaced: replaced.len() as u64,
                erased: plan.erased.len() as u64,
                to_bin: plan.bin.len() as u64,
                aside_total: plan.aside.len() as u64,
                aside: std::mem::take(&mut plan.aside),
                links: end.links_not_entered as u64,
                too_deep: end.too_deep as u64,
                ..std::mem::take(&mut s.said)
            };
            s.stage = match plan.is_empty() {
                true => Stage::Nothing,
                false => Stage::Ready(Box::new(plan)),
            };
        });
        Ok(())
    };
    let nothing = Found::Synced(Box::new(Synced {
        said: SyncReply {
            contents,
            ..SyncReply::default()
        },
        ..Synced::default()
    }));
    asked(session, env, lookups::start(session, nothing, most, work)?)
}

/// `reply`, about a synchronisation: its question is asked if the comparison is just over.
pub(super) fn asked(session: &Session, env: &Env, reply: Reply) -> Answer {
    let Reply::Sync(mut said) = reply else {
        return Ok(reply);
    };
    if said.running {
        return Ok(Reply::Sync(said));
    }
    let lookup = lookups::its(session, said.id, LookupKind::Sync)?;
    let set = |stage: Stage| {
        let mut before = Stage::Comparing;
        lookup.found(|found| {
            if let Found::Synced(s) = found {
                before = std::mem::replace(&mut s.stage, stage);
            }
        });
        before
    };
    let mut plan = None;
    lookup.found(|found| {
        if let Found::Synced(s) = found {
            match std::mem::take(&mut s.stage) {
                Stage::Ready(ready) => {
                    plan = Some(ready);
                    s.stage = Stage::Asking;
                }
                other => {
                    (said.running, said.asked) = match other {
                        Stage::Asked(op) => (false, Some(op)),
                        Stage::Asking => (true, None),
                        _ => (false, None),
                    };
                    s.stage = other;
                }
            }
        }
    });
    if let Some(plan) = plan {
        match Asked::new(session, env).ask_sync(&plan) {
            Ok(op) => {
                set(Stage::Asked(op));
                said.asked = Some(op);
            }
            // (it can be asked again)
            Err(why) => {
                set(Stage::Ready(plan));
                return Err(format!("{why} (recherche n° {})", said.id));
            }
        }
    }
    Ok(Reply::Sync(said))
}

impl Asked<'_> {
    /// Asks the person to allow `plan`; its number.
    fn ask_sync(&self, plan: &AgentSync) -> Result<OpId, String> {
        let work = plan.work();
        if let Some(why) = crate::archives::refused(&work) {
            return Err(match why.archive {
                Some(archive) => format!("{} est une archive.", quoted(&archive)),
                None => why.text,
            });
        }
        // (each side it copies to: an undo throws the copies away)
        let sides = [&plan.to_right, &plan.to_left];
        let mut sides = sides.into_iter().filter_map(|copies| copies.first());
        let undoable = sides.all(|copy| self.bin_at(copy.dest()));
        let mut plan = plan.clone();
        // (what is erased would not come back: neither version would be left)
        plan.undoable = undoable && plan.erased.is_empty();
        let undoable = plan.undoable;
        let elsewhere = self.elsewhere(&work);
        let agent = super::ops::agent(self.session)?;
        let asked = self.started(undoable, move |core| {
            let id = core.agent_ask_sync(agent, &plan, elsewhere);
            (id, Default::default())
        });
        match asked? {
            Reply::Started { id, .. } => Ok(id),
            _ => Err(super::session::BROKEN.into()),
        }
    }
}
