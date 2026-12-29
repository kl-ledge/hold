//! Two folders made alike for an agent: compared as a lookup, then asked to the person as one
//! operation, once the request that follows the lookup finds it over.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use hold_core::agents::protocol::{AsideWhy, LookupKind, Reply, SyncMode, SyncReply};
use hold_core::compare::{Options, Side};
use hold_core::ops::OpId;
use hold_core::ops::check::quoted;
use hold_core::path;
use hold_core::state::{AgentSync, CompareJob, Env, RemoteContents};

use super::lookups::{self, Found, Lookup};
use super::ops::Asked;
use super::read::{Answer, STOPPED, absolute, unlisted};
use super::session::Session;
use super::sizes::not_measured;
use crate::compare::{Asker, Event, run_local};
use crate::disk_usage::measure;
use crate::duplicates::DupSource;
use crate::finder::is_online_only;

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
            let case = !dirs.into_iter().all(&mut there);
            case.then_some(AsideWhy::OtherCase)
        });
        plan.hold_bin(|item| {
            let case = !there(path::parent(item.path()));
            case.then_some(AsideWhy::OtherCase)
        });

        plan.hold_copies(|copy| {
            let at = copy.source().path.clone();
            if !copy.source().is_dir {
                return match files.facts(&at) {
                    Some(facts) if is_online_only(facts.attrs) => Some(AsideWhy::Online),
                    Some(_) => None,
                    None => Some(AsideWhy::Unreadable),
                };
            }
            if lookup.stopped() {
                return None;
            }
            let (tree, gone) = measure(&*find, &at, &|| lookup.stopped(), &mut |_| {});
            copy.measured(tree.files(0).into(), tree.size(0));
            match tree.uncounted().online_only {
                _ if gone => Some(AsideWhy::Unreadable),
                0 => None,
                _ => Some(AsideWhy::Online),
            }
        });
        let bin: Vec<PathBuf> = plan.bin.iter().map(|b| b.path().clone()).collect();
        if !bin.is_empty() {
            let refused = ops.not_for_bin(&bin, &|| lookup.stopped());
            plan.hold_bin(|item| {
                let refused = refused.iter().any(|(p, _)| p == item.path());
                refused.then_some(AsideWhy::NoBin)
            });
        }
        let replaced: Vec<PathBuf> = plan.replaced().cloned().collect();
        if !replaced.is_empty() {
            plan.erased = ops.bin_refused(&replaced);
        }
        // (what is told once stopped is nothing to go by)
        if lookup.stopped() {
            return Err(STOPPED.into());
        }
        if plan.copies().count() > COPIES || replaced.len() + plan.bin.len() > LOST {
            return Err(format!(
                "C'est trop pour une seule question : {COPIES} copies, et {LOST} éléments remplacés ou mis à la corbeille au plus. Donnez des sous-dossiers, ou la personne peut le faire dans Hold, par « Comparer les dossiers »."
            ));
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
        let elsewhere = self.elsewhere(&work);
        let agent = super::ops::agent(self.session)?;
        let plan = plan.clone();
        let asked = self.started(undoable, move |core| {
            let id = core.agent_ask_sync(agent, &plan, undoable, elsewhere);
            (id, Default::default())
        });
        match asked? {
            Reply::Started { id, .. } => Ok(id),
            _ => Err(super::session::BROKEN.into()),
        }
    }
}
