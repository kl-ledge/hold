//! The files with the same content under a folder, searched for an agent: Ctrl Maj U's measure, then
//! the doublons' reading.

use hold_core::agents::protocol::{DuplicateCopy, DuplicateGroup, DuplicatesReply};
use hold_core::duplicates::{Group, size_groups};
use hold_core::ops::check::quoted;
use hold_core::state::Env;

use super::lookups::{self, Found, Lookup};
use super::read::{Answer, STOPPED, absolute, unlisted};
use super::session::Session;
use super::sizes::not_measured;
use crate::disk_usage::measure;
use crate::duplicates::find;

/// How many copies of a group are named.
const NAMED: usize = 20;

/// What a search of duplicates found so far.
#[derive(Default)]
pub(super) struct Doubles {
    files: u64,
    read: (u64, u64),
    groups: Vec<Group>,
    skipped: u32,
    unreadable: u32,
    online: u32,
}

impl Doubles {
    pub fn reply(&self, id: u64, running: bool, offset: usize, max: usize) -> DuplicatesReply {
        DuplicatesReply {
            id,
            running,
            files: self.files,
            read: self.read,
            wasted: self.groups.iter().map(Group::wasted).sum(),
            groups: (self.groups.iter().skip(offset).take(max))
                .map(told)
                .collect(),
            groups_total: self.groups.len() as u32,
            skipped: self.skipped,
            unreadable: self.unreadable,
            online_only: self.online,
        }
    }
}

fn told(group: &Group) -> DuplicateGroup {
    let copies = group.files.iter().take(NAMED).map(|copy| DuplicateCopy {
        path: copy.path.to_string_lossy().into_owned(),
        modified_ms: copy.modified_ms,
        links: copy.links.len() as u32,
        protected: copy.protected,
    });
    DuplicateGroup {
        size: group.size,
        wasted: group.wasted(),
        copies: copies.collect(),
        copies_total: group.files.len() as u32,
    }
}

/// Searches the folder `given` for files of `min` bytes or more with the same content.
pub(super) fn duplicates(
    session: &Session,
    env: Env,
    given: &str,
    min: u64,
    most: (u32, u32),
) -> Answer {
    let dir = absolute(given)?;
    let sources = &session.agents.sources;
    let (ops, source, files) = (
        sources.ops.clone(),
        sources.find.clone(),
        sources.dups.clone(),
    );
    let work = move |lookup: &Lookup| {
        let there = ops.look(&dir).map_err(|e| unlisted(e, &dir, &env))?;
        if let Some(why) = not_measured(&dir, there) {
            return Err(why);
        }
        source.lower_thread(source.spinning(&dir));
        let stopped = || lookup.stopped();
        let change = |change: &dyn Fn(&mut Doubles)| {
            lookup.found(|found| {
                if let Found::Doubles(d) = found {
                    change(d);
                }
            });
        };
        let (tree, gone) = measure(&*source, &dir, &stopped, &mut |p| {
            change(&|d| d.files = p.files);
        });
        let uncounted = tree.uncounted();
        if gone {
            return Err(format!("{} n'est plus accessible.", quoted(&dir)));
        }
        if tree.is_empty() && uncounted.unreadable > 0 {
            return Err(format!("Windows ne laisse pas lire {}.", quoted(&dir)));
        }
        if stopped() {
            return Err(STOPPED.into());
        }
        change(&|d| {
            d.files = tree.files(0).into();
            (d.unreadable, d.online) = (uncounted.unreadable, uncounted.online_only);
        });
        let groups = size_groups(&tree, 0, min, &stopped);
        drop(tree);
        let found = find(&*files, groups, &stopped, &mut |read, total| {
            change(&|d| d.read = (read, total));
        });
        if found.cancelled || stopped() {
            return Err(STOPPED.into());
        }
        lookup.found(|all| {
            if let Found::Doubles(d) = all {
                (d.groups, d.skipped) = (found.groups, found.skipped);
            }
        });
        Ok(())
    };
    let nothing = Found::Doubles(Doubles::default());
    lookups::start(session, nothing, most, work)
}
