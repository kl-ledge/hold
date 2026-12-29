//! `sync_folders`: two folders compared, then one question to the person for all that makes them
//! alike.

use std::collections::BTreeMap;

use hold_core::agents::protocol::{AsideWhy, LookupKind, Reply, Request, SyncMode, SyncReply};
use rmcp::RoleServer;
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use serde::{Deserialize, Serialize};

use super::lookup::{Following, STOPPED};
use super::sizes::count;
use super::{LONGEST, MOST, Server, json, timeout, unexpected};
use crate::paths::{item_name, to_windows};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SyncArgs {
    /// Absolute path of a folder.
    #[serde(default)]
    left: Option<String>,
    /// Absolute path of the folder to bring up to date. It must exist.
    #[serde(default)]
    right: Option<String>,
    /// update copies to the right what it lacks or has older; both does so both ways; mirror is
    /// update, and what only the right has goes to the recycle bin.
    #[serde(default)]
    mode: Mode,
    /// Read the files of the same size and date too: slow, but sure.
    #[serde(default)]
    contents: bool,
    /// In the place of the folders: the number of a comparison, to follow it.
    #[serde(default)]
    search: Option<u64>,
    /// With search: stop it.
    #[serde(default)]
    stop: bool,
    /// Seconds to wait for its end; it goes on after.
    #[serde(default = "timeout")]
    #[schemars(range(max = 60))]
    wait_s: u32,
}

#[derive(Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
enum Mode {
    #[default]
    Update,
    Both,
    Mirror,
}

impl From<Mode> for SyncMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Update => SyncMode::Update,
            Mode::Both => SyncMode::Both,
            Mode::Mirror => SyncMode::Mirror,
        }
    }
}

#[derive(Serialize)]
struct Synced {
    state: &'static str,
    meaning: String,
    /// The comparison's number, while it goes on.
    #[serde(skip_serializing_if = "Option::is_none")]
    search: Option<u64>,
    /// The operation the person is asked to allow.
    #[serde(skip_serializing_if = "Option::is_none")]
    operation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<Plan>,
    /// Paths under the two folders, by why they stay as they are; a folder's ends with a separator.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    left_alone: BTreeMap<&'static str, Vec<String>>,
    /// What the result lacks, in words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<String>,
}

#[derive(Serialize)]
struct Plan {
    files_to_right: u64,
    files_to_left: u64,
    bytes: u64,
    /// Of these files, those that take the place of an older one.
    over_older: u64,
    /// Of those older ones, those lost for good: no recycle bin takes them.
    lost_for_good: u64,
    /// Files and folders, a folder counting for one.
    to_recycle_bin: u64,
}

fn word(why: AsideWhy) -> &'static str {
    match why {
        AsideWhy::NewerRight => "newer_right",
        AsideWhy::OnlyRight => "only_right",
        AsideWhy::Size => "other_size",
        AsideWhy::Contents => "other_contents",
        AsideWhy::FileAndFolder => "file_and_folder",
        AsideWhy::Link => "link",
        AsideWhy::Unreadable => "unreadable",
        AsideWhy::Online => "only_online",
        AsideWhy::NoBin => "not_for_recycle_bin",
        AsideWhy::OtherCase => "folder_of_other_case",
    }
}

impl Server {
    pub(super) async fn synced(
        &self,
        context: &RequestContext<RoleServer>,
        args: &SyncArgs,
    ) -> Result<String, String> {
        let following = Following {
            search: args.search,
            offset: 0,
            stop: args.stop,
            limit: MOST,
            wait_s: args.wait_s,
        };
        let starts = args.left.is_some() || args.right.is_some();
        let request = match following.request(LookupKind::Sync, starts)? {
            Some(request) => request,
            None => {
                let (Some(left), Some(right)) = (&args.left, &args.right) else {
                    return Err("Give both left and right.".into());
                };
                Request::Sync {
                    left: to_windows(left, &self.caller)?,
                    right: to_windows(right, &self.caller)?,
                    mode: args.mode.into(),
                    contents: args.contents,
                    max: MOST,
                    wait_s: args.wait_s.min(LONGEST),
                }
            }
        };
        match self.ask(context, request).await {
            Ok(Reply::Sync(reply)) => Ok(self.synced_text(*reply)),
            Ok(Reply::Done) if args.stop => Ok(format!(
                "{STOPPED} If the person was asked already, the question stays: cancel its operation."
            )),
            other => Err(unexpected(other)),
        }
    }

    fn synced_text(&self, reply: SyncReply) -> String {
        if reply.running {
            return json(&Synced {
                state: "running",
                meaning: format!(
                    "The folders are being compared, {} files and folders listed: the person is asked nothing yet. Call again with search alone.",
                    reply.seen
                ),
                search: Some(reply.id),
                operation: None,
                plan: None,
                left_alone: BTreeMap::new(),
                missing: Vec::new(),
            });
        }
        let mut missing = Vec::new();
        if !reply.contents {
            missing.push(
                "Files of the same size and date count as equal: only contents reads them.".into(),
            );
        }
        if reply.aside_total > reply.aside.len() as u64 {
            missing.push(format!(
                "Only the first {} of the {} items left alone are given.",
                reply.aside.len(),
                reply.aside_total
            ));
        }
        if reply.online_only > 0 {
            missing.push(format!(
                "{} not compared: only online, reading would download.",
                count(reply.online_only, "file was", "files were")
            ));
        }
        if reply.links > 0 {
            missing.push(format!(
                "{} not followed: what is behind stays as it is.",
                count(
                    reply.links,
                    "link on both sides was",
                    "links on both sides were"
                )
            ));
        }
        if reply.too_deep > 0 {
            missing.push(format!(
                "{} not entered, too deep: what is in there stays as it is.",
                count(reply.too_deep, "folder was", "folders were")
            ));
        }
        let mut left_alone: BTreeMap<_, Vec<String>> = BTreeMap::new();
        for item in &reply.aside {
            let end = if item.is_dir { r"\" } else { "" };
            let path = item_name(&format!("{}{end}", item.path), &self.caller);
            left_alone.entry(word(item.why)).or_default().push(path);
        }
        let (state, meaning) = match reply.asked {
            Some(_) => (
                "asked_to_the_person",
                "Nothing changes before the person allows it in Hold, where the whole plan is shown. Tell them, then follow it with operation, by its number.",
            ),
            None => (
                "nothing_to_do",
                "Nothing is to be copied nor thrown away, and the person is asked nothing. See left_alone for what still differs.",
            ),
        };
        json(&Synced {
            state,
            meaning: meaning.into(),
            search: None,
            operation: reply.asked.map(|id| id.0),
            plan: reply.asked.map(|_| Plan {
                files_to_right: reply.to_right,
                files_to_left: reply.to_left,
                bytes: reply.bytes,
                over_older: reply.replaced,
                lost_for_good: reply.erased,
                to_recycle_bin: reply.to_bin,
            }),
            left_alone,
            missing,
        })
    }
}
