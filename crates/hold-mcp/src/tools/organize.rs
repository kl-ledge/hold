//! `organize`: a folder's files put in several folders by one call. The folders that are missing are
//! made first, then each group is a move of Hold's own, seen in its panel and undone like any other.
//! What each group takes is settled on one reading of the folder, before anything is made: a file
//! goes to one group only.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hold_core::agents::protocol::{Item, OperationReply, Reply, Request};
use hold_core::archive;
use hold_core::mask::Mask;
use hold_core::messages;
use hold_core::ops::{OpId, dest};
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

/// What Hold says of an operation that has nothing it can undo: the only refusals that `undo` of
/// several goes past. After any other (an undo under way, a remainder lost), a folder could be taken
/// away with files still in it.
const NOTHING_TO_UNDO: [&str; 2] = [messages::AGENT_OP_FINAL, messages::AGENT_OP_NOTHING];
/// The most groups: with the folders they make, all can be undone before Hold, which keeps the last
/// 100 operations, forgets the first.
const MOST_GROUPS: usize = 25;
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
    #[schemars(length(min = 1, max = 25))]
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

const NOT_WHOLE: &str = "Hold undid what it could of this operation, not all of it: some items were not put back. Tell the person, who can see it in Hold's Agents panel.";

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
    /// What `undo` takes to put the files back, and take away the folders made.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    undo: Vec<u64>,
    /// The folders made that undo cannot take away: no recycle bin there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    folders_that_stay: Vec<&'a str>,
}

/// Refuses where a move cannot go, before anything is made: Hold would say so after other groups
/// have moved.
/// `items` are those of from, whose folders are known, whatever their names. The path as Hold
/// writes it.
fn is_folder(path: &str, items: &[Item]) -> Result<String, String> {
    let refused = |why: String| Err(format!("Nothing was done: {why}"));
    let Some(clean) = path::clean(path) else {
        return refused(format!("{path} is not the path of a folder."));
    };
    if dest::not_a_server(&clean).is_err() {
        return refused(format!("{path} is a server, not a folder."));
    }
    let known = |at: &Path| (items.iter()).any(|i| i.is_dir && path::same(Path::new(&i.path), at));
    let mut at = Some(clean.clone());
    while let Some(here) = at {
        at = path::parent(&here);
        let name = path::title(&here);
        if at.is_some()
            && (name.ends_with(['.', ' ']) || (archive::opens_on_enter(&name) && !known(&here)))
        {
            return refused(format!(
                "{name:?} is an archive by its name, or ends with a dot or a space: organize only sorts between ordinary folders. Use move, copy or extract there."
            ));
        }
    }
    Ok(clean.to_string_lossy().into_owned())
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

/// The folder of a group, before the moves.
enum Ready {
    There,
    /// By an operation that can be undone.
    Made(u64),
    MadeForGood,
}

/// Whether an operation is over without a thing that Hold can undo. What it put in the recycle bin
/// is not in its results, but makes it undoable.
fn did_nothing(op: &OperationReply) -> bool {
    let over = matches!(
        op.state,
        AgentOpState::Done | AgentOpState::Failed | AgentOpState::Cancelled | AgentOpState::Refused
    );
    over && !op.undoable && op.results_total == 0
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
        let folder = is_folder(&destination(from, &group.folder, caller)?, items)?;
        let there = |i: &&Item| path::same(Path::new(&i.path), Path::new(&folder));
        // (in WSL, `Images` and `images` can both be there: the exact one first)
        let exact = items.iter().find(|i| i.path == folder);
        if let Some(there) = exact.or_else(|| items.iter().find(there)) {
            let name = item_name(&there.name, caller);
            if !there.is_dir {
                return Err(format!(
                    "Nothing was done: a file is already named {name:?}."
                ));
            }
            // (in WSL, `Images` and `images` are two folders, that Hold takes for one)
            if path::is_wsl(Path::new(from)) && there.path != folder {
                return Err(format!(
                    "Nothing was done: from has a folder {name:?}; give it by this exact name."
                ));
            }
        }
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
            let into = |t: &Taken| dest::inside(Path::new(&t.folder), Path::new(&item.path));
            if taken.iter().any(into) {
                return Err(format!(
                    "Nothing was done: {name:?} is both to move and where files go, or holds it."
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
        // (only a rule needs to know: an older Hold does not say)
        let hidden = hit.is_some() && (item.hidden.ok_or(TOO_OLD)? || name.starts_with('.'));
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
    // (two files in WSL, one for Hold, which would refuse the group)
    for t in &taken {
        let mut seen = HashSet::new();
        let twin = |s: &&String| !seen.insert(path::key(Path::new(s)));
        if let Some(twin) = t.sources.iter().find(twin) {
            return Err(format!(
                "Nothing was done: two files differ only by the case of their names, {:?}: move one of them first.",
                path::title(Path::new(twin))
            ));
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
        let from = is_folder(&from, &[])?;
        let items = self.whole_folder(context, &args.from).await?;
        let (taken, left_in_from) = share(&items, &from, &args.groups, &self.caller)?;

        let (mut undo, mut folders_that_stay) = (Vec::new(), Vec::new());
        let mut ready: HashSet<String> = HashSet::new();
        for group in taken.iter().filter(|t| !t.sources.is_empty()) {
            let folder = Path::new(&group.folder);
            let key = match path::is_wsl(folder) {
                true => group.folder.clone(),
                false => path::key(folder),
            };
            if !ready.insert(key) {
                continue;
            }
            match self.folder_ready(context, &items, group).await {
                Ok(Ready::There) => {}
                Ok(Ready::Made(id)) => undo.push(id),
                Ok(Ready::MadeForGood) => folders_that_stay.push(group.group.folder.as_str()),
                Err(why) => {
                    undo.reverse();
                    let mut made = String::new();
                    if !undo.is_empty() {
                        made += &format!(
                            " Folders were made before that: undo takes {undo:?} away, unless the link with Hold was cut."
                        );
                    }
                    if !folders_that_stay.is_empty() {
                        made += &format!(" These were made and stay: {folders_that_stay:?}.");
                    }
                    return Err(format!(
                        "No file was moved: {:?}: {why}{made}",
                        group.group.folder
                    ));
                }
            }
        }

        // (all are asked first: those on other disks run together)
        let (mut started, mut lost) = (Vec::new(), false);
        for group in &taken {
            if group.sources.is_empty() {
                started.push(None);
                continue;
            }
            if lost {
                started.push(Some(Err("Not started: the link with Hold was cut.".into())));
                continue;
            }
            let request = Request::Move {
                sources: group.sources.clone(),
                folder: group.folder.clone(),
                on_conflict: args.on_conflict.into(),
            };
            started.push(Some(match self.told(context, request).await {
                Ok(Ok(Reply::Started { id, .. })) => Ok(id),
                Ok(other) => Err(unexpected(other)),
                Err(_) => {
                    lost = true;
                    Err(LOST.into())
                }
            }));
        }
        let until = Instant::now() + MOVES;
        let (mut groups, mut whole) = (Vec::new(), true);
        for (group, started) in taken.iter().zip(started) {
            let (stands, problem) = match started {
                None => (None, None),
                Some(Err(why)) => (None, Some(why)),
                Some(Ok(_)) if lost => (None, Some(LOST.into())),
                Some(Ok(id)) => match self.followed(context, id, until).await {
                    Err(_) => {
                        lost = true;
                        (None, Some(LOST.into()))
                    }
                    Ok(op) => {
                        // (one that did nothing is refused by undo)
                        if !op.undone && !did_nothing(&op) {
                            undo.push(id.0);
                        }
                        let as_asked = op.state == AgentOpState::Done
                            && op.left_out.links == 0
                            && op.left_out.skipped == 0;
                        let names = Names::Changed {
                            sources: group.sources.iter().map(|s| bare_name(s)).collect(),
                            folder: PathBuf::from(&group.folder),
                        };
                        let stands = self.stands(op, &names);
                        let plain = as_asked
                            && stands.names.new_names.is_empty()
                            // (what changed of name deeper is not told)
                            && stands.names.merged == 0
                            && stands.missing.is_empty();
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
        // (the numbers of a link that was cut mean nothing to the next one)
        if lost {
            undo.clear();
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
            folders_that_stay,
        }))
    }

    /// Makes the folder of `group`, unless it is there.
    async fn folder_ready(
        &self,
        context: &RequestContext<RoleServer>,
        items: &[Item],
        group: &Taken<'_>,
    ) -> Result<Ready, String> {
        let folder = Path::new(&group.folder);
        if items.iter().any(|i| path::same(Path::new(&i.path), folder)) {
            return Ok(Ready::There);
        }
        let list = Request::ListFolder {
            path: group.folder.clone(),
            offset: 0,
            limit: 1,
            sort: SortSpec::default(),
        };
        if let Ok(Reply::Folder(_)) = self.told(context, list).await? {
            return Ok(Ready::There);
        }
        let path = group.folder.clone();
        let id = match self.ask(context, Request::CreateFolder { path }).await {
            Ok(Reply::Started { id, .. }) => id,
            other => return Err(unexpected(other)),
        };
        let until = Instant::now() + Duration::from_secs(FOLDER.into());
        let op = self.followed(context, id, until).await?;
        match (op.state, op.undoable) {
            (AgentOpState::Done, true) => Ok(Ready::Made(id.0)),
            (AgentOpState::Done, false) => Ok(Ready::MadeForGood),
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
        struct Refused {
            operation: u64,
            why: String,
        }
        #[derive(Serialize)]
        struct Undone<'a> {
            state: &'static str,
            undone: Vec<u64>,
            /// How many items these put back in their folders.
            #[serde(skip_serializing_if = "is_zero")]
            items: usize,
            /// Those with nothing that Hold can undo, passed over.
            #[serde(skip_serializing_if = "Vec::is_empty")]
            passed_over: Vec<Refused>,
            #[serde(skip_serializing_if = "<[u64]>::is_empty")]
            not_undone: &'a [u64],
            #[serde(skip_serializing_if = "Option::is_none")]
            stopped_at: Option<Operation>,
            #[serde(skip_serializing_if = "Option::is_none")]
            why: Option<String>,
        }
        let until = Instant::now() + MOVES;
        let (mut undone, mut items, mut passed_over) = (Vec::new(), 0, Vec::new());
        let (mut not_undone, mut stopped_at, mut why) = (&operations[..0], None, None);
        for (at, &operation) in operations.iter().enumerate() {
            let id = OpId(operation);
            let before = self.followed(context, id, Instant::now()).await.ok();
            // (by a call before this one, or by the person)
            if before.as_ref().is_some_and(|op| op.undone) {
                undone.push(operation);
                continue;
            }
            match self.told(context, Request::Undo { id }).await {
                Ok(Ok(Reply::Started { id, .. })) => {
                    match self.followed(context, id, until).await {
                        Ok(op) => {
                            let back = op.results_total as usize;
                            let stands = self.stands(op, &Names::No);
                            // (not when it left items as they are)
                            if stands.state == "done" {
                                items += back;
                                // (an undo that only had a remainder to bring back ends well too:
                                // what was lost before may still be in the folder of the next)
                                let asked = OpId(operation);
                                match self.followed(context, asked, Instant::now()).await {
                                    Ok(op) if op.undone => {
                                        undone.push(operation);
                                        continue;
                                    }
                                    Ok(_) => why = Some(NOT_WHOLE.to_string()),
                                    Err(_) => why = Some(LOST.to_string()),
                                }
                            }
                            stopped_at = Some(stands);
                        }
                        Err(_) => why = Some(LOST.to_string()),
                    }
                }
                Ok(refused) => {
                    let refused = unexpected(refused);
                    // (no reason to leave the others)
                    if NOTHING_TO_UNDO.contains(&refused.as_str())
                        && before.is_some_and(|op| did_nothing(&op))
                    {
                        passed_over.push(Refused {
                            operation,
                            why: refused,
                        });
                        continue;
                    }
                    why = Some(refused);
                }
                Err(_) => why = Some(LOST.to_string()),
            }
            not_undone = &operations[at..];
            break;
        }
        Ok(json(&Undone {
            state: match not_undone.is_empty() && passed_over.is_empty() {
                true => "done",
                false => "not_all_undone",
            },
            undone,
            items,
            passed_over,
            not_undone,
            stopped_at,
            why,
        }))
    }
}
