//! `organize`: a folder's files put in several folders by one call. The folders that are missing are
//! made first, then each group is a move of Hold's own, seen in its panel and undone like any other.
//! What each group takes is settled on one reading of the folder, before anything is made: a file
//! goes to one group only.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{Item, OperationReply, Reply, Request};
use hold_core::mask::Mask;
use hold_core::ops::OpId;
use hold_core::path;
use hold_core::sort::SortSpec;
use hold_core::state::AgentOpState;
use rmcp::RoleServer;
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use serde::{Deserialize, Serialize};

use super::pick::{self, TOO_OLD, is_zero};
use super::{Clash, LOST, Names, Operation, Server, bare_name, json, unexpected};
use crate::paths::{Caller, child, item_name, to_windows};

/// The most groups: each is an operation, and an agent has 32 unfinished at most.
const MOST_GROUPS: usize = 30;
/// How long the moves are waited for, all together, and how long a folder is.
const MOVES: Duration = Duration::from_secs(30);
const FOLDER: u32 = 10;
/// How many of the files left are named.
const NAMED: usize = 20;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OrganizeArgs {
    /// Absolute path of the folder whose files are sorted.
    pub from: String,
    #[schemars(length(min = 1, max = 30))]
    pub groups: Vec<Group>,
    /// When a name is taken: ask the person in Hold (that group waits), skip the file, or
    /// keep_both, under a free name.
    #[serde(default)]
    pub on_conflict: Clash,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Group {
    /// Where they go: a folder in from, by its name, or an absolute path. Made when missing.
    folder: String,
    /// Patterns of file names: ["*.jpg", "*.png"].
    #[serde(default, rename = "match")]
    patterns: Vec<String>,
    /// Whole names.
    #[serde(default)]
    names: Vec<String>,
}

/// What a group takes, settled.
struct Taken<'a> {
    group: &'a Group,
    folder: String,
    sources: Vec<String>,
}

/// What stays in the folder.
#[derive(Default, Serialize)]
struct Left {
    files: usize,
    /// The first of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    names: Vec<String>,
    /// Those that match but are hidden: only names take them.
    #[serde(skip_serializing_if = "is_zero")]
    hidden_matched: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hidden_names: Vec<String>,
}

#[derive(Serialize)]
struct Done<'a> {
    folder: &'a str,
    taken: usize,
    /// How it went, unless all it took is there under its own name.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    stands: Option<Operation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
}

#[derive(Serialize)]
struct Organized<'a> {
    state: &'static str,
    groups: Vec<Done<'a>>,
    left_in_from: Left,
    /// What `undo` takes to put everything back.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    undo: Vec<u64>,
}

/// Where a group's files go, as Hold writes it.
fn destination(from: &str, folder: &str, caller: &Caller) -> Result<String, String> {
    if let Ok(absolute) = to_windows(folder, caller) {
        return Ok(absolute);
    }
    let mut parts = folder.trim_end_matches(['/', '\\']).split(['/', '\\']);
    parts.try_fold(from.to_string(), |at, part| {
        child(&at, part, caller).map_err(|_| {
            format!("{folder:?} is neither the name of a folder in from nor an absolute path.")
        })
    })
}

/// Shares the files of `items`, the whole folder `from`, between `groups`.
fn share<'a>(
    items: &[Item],
    from: &str,
    groups: &'a [Group],
    caller: &Caller,
) -> Result<(Vec<Taken<'a>>, Left), String> {
    let there: Vec<String> = (items.iter())
        .map(|item| item_name(&item.name, caller))
        .collect();
    // (a name goes where it is given, whatever the patterns before it)
    let mut named: HashMap<&str, usize> = HashMap::new();
    let (mut unknown, mut twice) = (Vec::new(), Vec::new());
    for (g, group) in groups.iter().enumerate() {
        for name in &group.names {
            let found = pick::given(&there, std::slice::from_ref(name));
            if found.is_empty() {
                unknown.push(name.as_str());
            }
            for name in found {
                if named.insert(name, g).is_some() {
                    twice.push(name);
                }
            }
        }
    }
    let list = |names: &[&str]| names[..names.len().min(NAMED)].join(", ");
    if !unknown.is_empty() {
        return Err(format!(
            "Nothing was done: these names are not directly in from: {}.",
            list(&unknown)
        ));
    }
    if !twice.is_empty() {
        return Err(format!(
            "Nothing was done: these names are given more than once: {}.",
            list(&twice)
        ));
    }
    let mut taken = Vec::new();
    for group in groups {
        let folder = destination(from, &group.folder, caller)?;
        if path::same(Path::new(&folder), Path::new(from)) {
            return Err("Nothing was done: a group cannot go to from itself.".into());
        }
        taken.push(Taken {
            group,
            folder,
            sources: Vec::new(),
        });
    }
    let masks: Vec<Vec<Mask>> = (groups.iter())
        .map(|g| g.patterns.iter().map(|p| Mask::parse(p)).collect())
        .collect();
    let mut left = Left::default();
    for (item, name) in items.iter().zip(&there) {
        if let Some(&g) = named.get(name.as_str()) {
            let same = |t: &Taken| path::same(Path::new(&t.folder), Path::new(&item.path));
            if taken.iter().any(same) {
                return Err(format!(
                    "Nothing was done: {name:?} is both to move and where files go."
                ));
            }
            taken[g].sources.push(item.path.clone());
            continue;
        }
        if item.is_dir {
            continue;
        }
        let hit = masks
            .iter()
            .position(|m| m.iter().any(|m| m.matches(name, false)));
        let hidden = item.hidden.ok_or(TOO_OLD)? || name.starts_with('.');
        match hit {
            Some(g) if !hidden => taken[g].sources.push(item.path.clone()),
            _ => {
                left.files += 1;
                if hit.is_some() {
                    left.hidden_matched += 1;
                    if left.hidden_names.len() < NAMED {
                        left.hidden_names.push(name.clone());
                    }
                } else if left.names.len() < NAMED {
                    left.names.push(name.clone());
                }
            }
        }
    }
    if let Some(many) = taken.iter().find(|t| t.sources.len() > pick::MOST) {
        return Err(format!(
            "Nothing was done: {} files go to {:?}, {} at most per group.",
            many.sources.len(),
            many.group.folder,
            pick::MOST
        ));
    }
    if taken.iter().all(|t| t.sources.is_empty()) {
        return Err(format!(
            "Nothing was done: no file directly in from matches. It has {} files{}.",
            left.files,
            match left.names.is_empty() {
                true => String::new(),
                false => format!(", such as {}", left.names.join(", ")),
            }
        ));
    }
    Ok((taken, left))
}

impl Server {
    pub(super) async fn organized(
        &self,
        context: &RequestContext<RoleServer>,
        args: &OrganizeArgs,
    ) -> Result<String, String> {
        if args.groups.is_empty() || args.groups.len() > MOST_GROUPS {
            return Err(format!("Give 1 to {MOST_GROUPS} groups."));
        }
        for group in &args.groups {
            if group.patterns.is_empty() && group.names.is_empty() {
                return Err(format!(
                    "The group of {:?} has neither match nor names.",
                    group.folder
                ));
            }
            pick::check(&group.patterns)?;
        }
        let from = to_windows(&args.from, &self.caller)?;
        let items = self.whole_folder(context, &args.from).await?;
        let (taken, left_in_from) = share(&items, &from, &args.groups, &self.caller)?;

        let mut undo = Vec::new();
        let mut ready: HashSet<String> = HashSet::new();
        for group in taken.iter().filter(|t| !t.sources.is_empty()) {
            if ready.insert(group.folder.to_lowercase())
                && let Some(id) =
                    self.folder_ready(context, &items, group)
                        .await
                        .map_err(|why| {
                            let made = match undo.len() {
                                0 => String::new(),
                                n => format!(" {n} folders were made before that, and stay."),
                            };
                            format!("No file was moved: {:?}: {why}{made}", group.group.folder)
                        })?
            {
                undo.push(id);
            }
        }

        // (all are asked first: those on other disks run together)
        let mut started = Vec::new();
        for group in &taken {
            let request = Request::Move {
                sources: group.sources.clone(),
                folder: group.folder.clone(),
                on_conflict: args.on_conflict.into(),
            };
            started.push(match group.sources.is_empty() {
                true => None,
                false => Some(match self.ask(context, request).await {
                    Ok(Reply::Started { id, .. }) => {
                        undo.push(id.0);
                        Ok(id)
                    }
                    other => Err(unexpected(other)),
                }),
            });
        }
        let until = Instant::now() + MOVES;
        let (mut groups, mut whole) = (Vec::new(), true);
        for (group, started) in taken.iter().zip(started) {
            let (stands, problem) = match started {
                None => (None, None),
                Some(Err(why)) => (None, Some(why)),
                Some(Ok(id)) => match self.followed(context, id, until).await {
                    Err(_) => (None, Some(LOST.into())),
                    Ok(op) => {
                        let as_asked = op.state == AgentOpState::Done
                            && op.results_total as usize == group.sources.len()
                            && op.left_out.links == 0
                            && op.left_out.skipped == 0;
                        let names = Names::Changed {
                            sources: group.sources.iter().map(|s| bare_name(s)).collect(),
                            folder: PathBuf::from(&group.folder),
                        };
                        let stands = self.stands(op, &names);
                        let plain = as_asked && stands.names.new_names.is_empty();
                        whole &= as_asked;
                        ((!plain).then_some(stands), None)
                    }
                },
            };
            whole &= problem.is_none();
            groups.push(Done {
                folder: &group.group.folder,
                taken: group.sources.len(),
                stands,
                problem,
            });
        }
        undo.reverse();
        Ok(json(&Organized {
            state: if whole {
                "done"
            } else {
                "not_all_done: see groups"
            },
            groups,
            left_in_from,
            undo,
        }))
    }

    /// Makes the folder of `group`, unless it is there; the number of the operation that can be
    /// undone.
    async fn folder_ready(
        &self,
        context: &RequestContext<RoleServer>,
        items: &[Item],
        group: &Taken<'_>,
    ) -> Result<Option<u64>, String> {
        let folder = Path::new(&group.folder);
        if let Some(there) = items
            .iter()
            .find(|i| path::same(Path::new(&i.path), folder))
        {
            return match there.is_dir {
                true => Ok(None),
                false => Err("a file has that name.".into()),
            };
        }
        let list = Request::ListFolder {
            path: group.folder.clone(),
            offset: 0,
            limit: 1,
            sort: SortSpec::default(),
        };
        if let Ok(Reply::Folder(_)) = self.ask(context, list).await {
            return Ok(None);
        }
        let path = group.folder.clone();
        let id = match self.ask(context, Request::CreateFolder { path }).await {
            Ok(Reply::Started { id, .. }) => id,
            other => return Err(unexpected(other)),
        };
        let until = Instant::now() + Duration::from_secs(FOLDER.into());
        let op = self.followed(context, id, until).await?;
        match op.state {
            AgentOpState::Done => Ok(op.undoable.then_some(id.0)),
            _ => Err(json(&self.stands(op, &Names::No))),
        }
    }

    /// Where operation `id` stands, at its end or at `until`.
    async fn followed(
        &self,
        context: &RequestContext<RoleServer>,
        id: OpId,
        until: Instant,
    ) -> Result<OperationReply, String> {
        let wait_s = until.saturating_duration_since(Instant::now()).as_secs() as u32;
        match self.ask(context, Request::Operation { id, wait_s }).await {
            Ok(Reply::Operation(op)) => Ok(op),
            other => Err(unexpected(other)),
        }
    }

    /// Undoes `operations` in turn, each once the one before is over; stops at the first that is
    /// not whole.
    pub(super) async fn undone(
        &self,
        context: &RequestContext<RoleServer>,
        operations: &[u64],
    ) -> Result<String, String> {
        #[derive(Serialize)]
        struct Undone<'a> {
            state: &'static str,
            undone: &'a [u64],
            /// How many items these put back.
            items: u32,
            #[serde(skip_serializing_if = "<[u64]>::is_empty")]
            not_undone: &'a [u64],
            #[serde(skip_serializing_if = "Option::is_none")]
            stopped_at: Option<Operation>,
            #[serde(skip_serializing_if = "Option::is_none")]
            why: Option<String>,
        }
        let (until, mut items) = (Instant::now() + MOVES, 0);
        for (at, &operation) in operations.iter().enumerate() {
            let id = OpId(operation);
            let end = match self.ask(context, Request::Undo { id }).await {
                Ok(Reply::Started { id, .. }) => match self.followed(context, id, until).await {
                    Ok(op) => {
                        let back = op.results_total;
                        let stands = self.stands(op, &Names::No);
                        // (not when it left items as they are)
                        if stands.state == "done" {
                            items += back;
                            continue;
                        }
                        Ok(stands)
                    }
                    Err(_) => Err(LOST.to_string()),
                },
                other => Err(unexpected(other)),
            };
            let (stopped_at, why) = match end {
                Ok(stands) => (Some(stands), None),
                Err(why) => (None, Some(why)),
            };
            return Ok(json(&Undone {
                state: "not_all_undone",
                undone: &operations[..at],
                items,
                not_undone: &operations[at..],
                stopped_at,
                why,
            }));
        }
        Ok(json(&Undone {
            state: "done",
            undone: operations,
            items,
            not_undone: &[],
            stopped_at: None,
            why: None,
        }))
    }
}
