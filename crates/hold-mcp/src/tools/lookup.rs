//! `compare_folders` and `find_duplicates`: what goes on in Hold after its answer, under a number
//! the same tool follows it by.

use std::collections::BTreeMap;

use hold_core::agents::protocol::{
    ComparedReply, DiffKind, DuplicateCopy, DuplicatesReply, LookupKind, Reply, Request,
};
use rmcp::RoleServer;
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use serde::{Deserialize, Serialize};

use super::sizes::count;
use super::{LONGEST, MOST, Server, date, json, most, timeout, unexpected, yes};
use crate::paths::{item_name, to_windows};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompareArgs {
    /// Absolute path of a folder.
    #[serde(default)]
    left: Option<String>,
    /// Absolute path of the folder it is compared with.
    #[serde(default)]
    right: Option<String>,
    #[serde(default = "yes")]
    subfolders: bool,
    /// Read the files of the same size and date too: slow, but sure.
    #[serde(default)]
    contents: bool,
    /// Files of the same size are the same, whatever their dates.
    #[serde(default)]
    ignore_date: bool,
    /// In the place of the folders: the number of a comparison, to follow it or read more.
    #[serde(default)]
    search: Option<u64>,
    /// With search: next_offset of the previous result.
    #[serde(default)]
    offset: u32,
    /// With search: stop it.
    #[serde(default)]
    stop: bool,
    #[serde(default = "most")]
    #[schemars(range(min = 1, max = 200))]
    limit: u32,
    /// Seconds to wait for its end; it goes on after.
    #[serde(default = "timeout")]
    #[schemars(range(max = 60))]
    wait_s: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DuplicatesArgs {
    /// Absolute path of the folder.
    #[serde(default)]
    path: Option<String>,
    /// Smallest size of a file, in bytes.
    #[serde(default = "one_mb")]
    min_size: u64,
    /// In the place of path: the number of a search, to follow it or read more.
    #[serde(default)]
    search: Option<u64>,
    /// With search: next_offset of the previous result.
    #[serde(default)]
    offset: u32,
    /// With search: stop it.
    #[serde(default)]
    stop: bool,
    /// How many groups at most.
    #[serde(default = "fifty")]
    #[schemars(range(min = 1, max = 200))]
    limit: u32,
    /// Seconds to wait for its end; it goes on after.
    #[serde(default = "timeout")]
    #[schemars(range(max = 60))]
    wait_s: u32,
}

fn one_mb() -> u64 {
    1024 * 1024
}

fn fifty() -> u32 {
    50
}

/// What both tools say of where it is.
#[derive(Serialize)]
struct Stands {
    state: &'static str,
    /// What it is doing, and what to do.
    #[serde(skip_serializing_if = "Option::is_none")]
    meaning: Option<String>,
    /// Its number, while there is more to come or to read.
    #[serde(skip_serializing_if = "Option::is_none")]
    search: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_offset: Option<u32>,
    /// What the result lacks, in words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<String>,
}

#[derive(Serialize)]
struct Comparison {
    #[serde(flatten)]
    stands: Stands,
    equal_files: u64,
    counts: BTreeMap<&'static str, u64>,
    /// Paths under the two folders; a folder's ends with a separator.
    differences: BTreeMap<&'static str, Vec<String>>,
}

#[derive(Serialize)]
struct Duplicates {
    #[serde(flatten)]
    stands: Stands,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes_to_free: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    groups: Option<Vec<Group>>,
}

#[derive(Serialize)]
struct Group {
    bytes_each: u64,
    /// By keeping one, and those to leave.
    bytes_to_free: u64,
    /// When they are not all given.
    #[serde(skip_serializing_if = "Option::is_none")]
    copies_total: Option<u32>,
    copies: Vec<Copy>,
}

#[derive(Serialize)]
struct Copy {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    leave: Option<&'static str>,
    /// Names of the very same file: removing this one frees nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    other_names: Option<u32>,
}

fn word(kind: DiffKind) -> &'static str {
    match kind {
        DiffKind::OnlyLeft => "only_left",
        DiffKind::OnlyRight => "only_right",
        DiffKind::NewerLeft => "newer_left",
        DiffKind::NewerRight => "newer_right",
        DiffKind::Size => "other_size",
        DiffKind::Contents => "other_contents",
        DiffKind::FileAndFolder => "file_and_folder",
        DiffKind::OneLink => "link_on_one_side",
        DiffKind::Unreadable => "unreadable",
    }
}

/// The part of the arguments that follows a search.
pub(super) struct Following {
    pub search: Option<u64>,
    pub offset: u32,
    pub stop: bool,
    pub limit: u32,
    pub wait_s: u32,
}

impl Following {
    /// What to ask to follow; `None` to start. `starts`: something to start is given.
    pub fn request(&self, about: LookupKind, starts: bool) -> Result<Option<Request>, String> {
        match (self.search, starts) {
            (Some(id), false) if self.stop => Ok(Some(Request::StopLookup { id, about })),
            (Some(id), false) => Ok(Some(Request::Lookup {
                id,
                about,
                offset: self.offset,
                max: self.limit.clamp(1, MOST),
                wait_s: self.wait_s.min(LONGEST),
            })),
            (None, true) if !self.stop && self.offset == 0 => Ok(None),
            (None, true) => Err("offset and stop go with search alone.".into()),
            _ => Err("Give either what to look at, or search alone.".into()),
        }
    }
}

pub(super) const STOPPED: &str = "Stopped.";

impl Server {
    pub(super) async fn compared(
        &self,
        context: &RequestContext<RoleServer>,
        args: &CompareArgs,
    ) -> Result<String, String> {
        let following = Following {
            search: args.search,
            offset: args.offset,
            stop: args.stop,
            limit: args.limit,
            wait_s: args.wait_s,
        };
        let starts = args.left.is_some() || args.right.is_some();
        let request = match following.request(LookupKind::Compare, starts)? {
            Some(request) => request,
            None => {
                let (Some(left), Some(right)) = (&args.left, &args.right) else {
                    return Err("Give both left and right.".into());
                };
                Request::Compare {
                    left: to_windows(left, &self.caller)?,
                    right: to_windows(right, &self.caller)?,
                    subfolders: args.subfolders,
                    contents: args.contents,
                    ignore_date: args.ignore_date,
                    max: args.limit.clamp(1, MOST),
                    wait_s: args.wait_s.min(LONGEST),
                }
            }
        };
        match self.ask(context, request).await {
            Ok(Reply::Compared(reply)) => Ok(self.compared_text(args.offset, reply)),
            Ok(Reply::Done) if args.stop => Ok(STOPPED.into()),
            other => Err(unexpected(other)),
        }
    }

    pub(super) async fn duplicated(
        &self,
        context: &RequestContext<RoleServer>,
        args: &DuplicatesArgs,
    ) -> Result<String, String> {
        let following = Following {
            search: args.search,
            offset: args.offset,
            stop: args.stop,
            limit: args.limit,
            wait_s: args.wait_s,
        };
        let request = match (
            following.request(LookupKind::Duplicates, args.path.is_some())?,
            &args.path,
        ) {
            (None, Some(path)) => Request::Duplicates {
                path: to_windows(path, &self.caller)?,
                min: args.min_size,
                max: args.limit.clamp(1, MOST),
                wait_s: args.wait_s.min(LONGEST),
            },
            (Some(request), _) => request,
            (None, None) => return Err("Give path.".into()),
        };
        match self.ask(context, request).await {
            Ok(Reply::Duplicates(reply)) => Ok(self.duplicates_text(args.offset, reply)),
            Ok(Reply::Done) if args.stop => Ok(STOPPED.into()),
            other => Err(unexpected(other)),
        }
    }

    fn compared_text(&self, offset: u32, reply: ComparedReply) -> String {
        let next = offset.saturating_add(reply.items.len() as u32);
        let more = reply.running || next < reply.items_total;
        let mut missing = Vec::new();
        if !reply.contents {
            missing.push(
                "Files of the same size, and date unless ignore_date, count as equal: only contents reads them."
                    .into(),
            );
        }
        let all: u64 = reply.counts.iter().map(|(_, n)| n).sum();
        if all > u64::from(reply.items_total) {
            missing.push(format!(
                "Only the first {} of the {all} differences can be read; counts has them all.",
                reply.items_total
            ));
        }
        if reply.online_only > 0 {
            missing.push(format!(
                "{} not compared, and in no count: only online, reading would download.",
                count(reply.online_only, "file was", "files were")
            ));
        }
        if reply.links > 0 {
            missing.push(format!(
                "{} not followed: what is behind was not compared.",
                count(
                    reply.links,
                    "link on both sides was",
                    "links on both sides were"
                )
            ));
        }
        if reply.too_deep > 0 {
            missing.push(format!(
                "{} not entered, too deep: what is in there was not compared.",
                count(reply.too_deep, "folder was", "folders were")
            ));
        }
        let mut differences: BTreeMap<_, Vec<String>> = BTreeMap::new();
        for item in reply.items {
            let end = match item.is_dir {
                true => r"\",
                false => "",
            };
            let path = item_name(&format!("{}{end}", item.path), &self.caller);
            differences.entry(word(item.kind)).or_default().push(path);
        }
        let meaning = reply.running.then(|| {
            format!(
                "It goes on, {} files and folders listed and {} bytes compared: this is not all. Call again with search and offset.",
                reply.seen, reply.read
            )
        });
        json(&Comparison {
            stands: Stands {
                state: state(reply.running),
                meaning,
                search: more.then_some(reply.id),
                next_offset: more.then_some(next),
                missing,
            },
            equal_files: reply.equal,
            counts: (reply.counts.iter())
                .map(|(kind, n)| (word(*kind), *n))
                .collect(),
            differences,
        })
    }

    fn duplicates_text(&self, offset: u32, reply: DuplicatesReply) -> String {
        let next = offset.saturating_add(reply.groups.len() as u32);
        let left = !reply.running && next < reply.groups_total;
        let mut missing = Vec::new();
        if reply.groups_found > reply.groups_total {
            missing.push(format!(
                "Only the first {} of the {} groups can be read; bytes_to_free is for them all.",
                reply.groups_total, reply.groups_found
            ));
        }
        if reply.skipped > 0 {
            missing.push(format!(
                "{} not be compared: in use, changed or refused.",
                count(reply.skipped.into(), "file could", "files could")
            ));
        }
        if reply.unreadable > 0 {
            missing.push(format!(
                "{} not be read.",
                count(reply.unreadable.into(), "folder could", "folders could")
            ));
        }
        if reply.online_only > 0 {
            missing.push(format!(
                "{} only online, never read.",
                count(reply.online_only.into(), "file is", "files are")
            ));
        }
        let meaning = reply.running.then(|| {
            let doing = match reply.read {
                (_, 0) => format!("walks the folder, {} files so far", reply.files),
                (done, total) => format!("reads the files, {done} of {total} bytes"),
            };
            format!("It {doing}. No group before its end: call again with search.")
        });
        let groups = reply.groups.into_iter().map(|group| Group {
            bytes_each: group.size,
            bytes_to_free: group.wasted,
            copies_total: (group.copies.len() < group.copies_total as usize)
                .then_some(group.copies_total),
            copies: group.copies.into_iter().map(|c| self.copy_of(c)).collect(),
        });
        json(&Duplicates {
            bytes_to_free: (!reply.running).then_some(reply.wasted),
            groups: (!reply.running).then(|| groups.collect()),
            stands: Stands {
                state: state(reply.running),
                meaning,
                search: (reply.running || left).then_some(reply.id),
                next_offset: left.then_some(next),
                missing,
            },
        })
    }

    fn copy_of(&self, copy: DuplicateCopy) -> Copy {
        Copy {
            path: self.path(&copy.path),
            modified: date(copy.modified_ms),
            leave: (copy.protected).then_some("It belongs to Windows or to a program."),
            other_names: (copy.links > 0).then_some(copy.links),
        }
    }
}

fn state(running: bool) -> &'static str {
    if running { "running" } else { "done" }
}
