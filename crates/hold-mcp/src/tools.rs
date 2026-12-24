//! The tools of the MCP server: each turns its arguments into a request, asks Hold off the async
//! thread, and gives the reply as compact JSON, with what is missing said in words. What went
//! wrong is a result marked `isError`, not a protocol error, so that the model reads it.

use std::sync::Arc;

use hold_core::agents::protocol::{
    FilesReply, FolderReply, Item, NamesReply, Reply, Request, StatusReply,
};
use hold_core::search::{Advanced, ContentRule, DateRule, Places, SizeRule};
use hold_core::sort::{SortDir, SortKey, SortSpec};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::Offset;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use rmcp::{RoleServer, ServerHandler, tool, tool_handler, tool_router};
use serde::{Deserialize, Serialize};

use crate::link::{ClientName, Link};
use crate::paths::{Caller, to_caller, to_windows};

/// The most items of a result, and how many without a `limit`.
const MOST: u32 = 200;
/// The longest search of files, in seconds, and how long without a `timeout_s`.
const LONGEST: u32 = 60;
const TIMEOUT: u32 = 30;

/// The MCP server.
pub struct Server {
    caller: Caller,
    link: Arc<dyn Link>,
    client: ClientName,
}

impl Server {
    /// A server for `caller`, which asks through `link` and writes the client's name in
    /// `client` before its first call.
    pub fn new(caller: Caller, link: Arc<dyn Link>, client: ClientName) -> Self {
        Self {
            caller,
            link,
            client,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListFolderArgs {
    /// Absolute path of the folder, or of an archive (zip, 7z, rar…) or a folder in it.
    path: String,
    /// How many entries to skip: next_offset of the previous result.
    #[serde(default)]
    offset: u32,
    /// How many entries at most, 200 at most.
    #[serde(default = "most")]
    #[schemars(range(min = 1, max = 200))]
    limit: u32,
    /// The order of the whole list; folders always come first.
    #[serde(default)]
    sort: Sort,
    /// Z to A, biggest or newest first.
    #[serde(default)]
    descending: bool,
}

#[derive(Default, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
enum Sort {
    #[default]
    Name,
    Extension,
    Size,
    Modified,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchNamesArgs {
    /// Words the name must hold, in any order, without case. A word with * or ? must match the
    /// whole name (*.pdf, *report*).
    query: String,
    /// Only under this folder (absolute path); every indexed drive without it.
    #[serde(default)]
    path: Option<String>,
    /// Hidden and system entries too.
    #[serde(default)]
    hidden: bool,
    /// How many results at most, 200 at most.
    #[serde(default = "most")]
    #[schemars(range(min = 1, max = 200))]
    limit: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchFilesArgs {
    /// Absolute path of the folder to search.
    path: String,
    /// Words the name must hold, in any order, without case. A word with * or ? must match the
    /// whole name (*.pdf, *report*).
    /// Every name without it.
    #[serde(default)]
    name: Option<String>,
    /// Text the file must hold. Folders and members of archives are then not found.
    #[serde(default)]
    content: Option<String>,
    /// content is a regular expression.
    #[serde(default)]
    regex: bool,
    /// content is searched with its case.
    #[serde(default)]
    case_sensitive: bool,
    /// content is searched as whole words.
    #[serde(default)]
    whole_words: bool,
    /// Smallest size of the file, in bytes. Not together with max_size. Folders are then not
    /// found.
    #[serde(default)]
    min_size: Option<u64>,
    /// Biggest size of the file, in bytes. Not together with min_size. Folders are then not
    /// found.
    #[serde(default)]
    max_size: Option<u64>,
    /// Modified at this time or later: ISO 8601, 2026-12-01 or 2026-12-01T08:00:00+01:00; UTC
    /// without an offset.
    #[serde(default)]
    modified_since: Option<String>,
    /// Search the subfolders too.
    #[serde(default = "yes")]
    subfolders: bool,
    /// Search the names in archives (zip, 7z, rar…) too.
    #[serde(default)]
    archives: bool,
    /// Hidden and system entries too, and what is in hidden folders.
    #[serde(default)]
    hidden: bool,
    /// Find folders too, not only files.
    #[serde(default = "yes")]
    folders: bool,
    /// How many results at most, 200 at most.
    #[serde(default = "most")]
    #[schemars(range(min = 1, max = 200))]
    limit: u32,
    /// Seconds after which the search stops and gives what it found, 60 at most.
    #[serde(default = "timeout")]
    #[schemars(range(min = 1, max = 60))]
    timeout_s: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ShowArgs {
    /// Absolute path of the folder to open, or of the file to select in its folder.
    path: String,
}

fn most() -> u32 {
    MOST
}

fn timeout() -> u32 {
    TIMEOUT
}

fn yes() -> bool {
    true
}

#[tool_router]
impl Server {
    #[tool(
        description = "The drives of the PC (free and total bytes, whether search_names covers them), and what the person sees in Hold: the folder of each pane, which pane is active, and the entries they marked (\"the files I marked\" are these).",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn status(&self, context: RequestContext<RoleServer>) -> CallToolResult {
        result(match self.ask(&context, Request::Status).await {
            Ok(Reply::Status(status)) => Ok(self.status_text(status)),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "Lists a folder or an archive, sorted, hidden entries included, 200 entries at most per call. total is the number of entries of the folder; when next_offset is given, more follow: call again with it as offset. Sizes are in bytes, dates in UTC.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_folder(
        &self,
        Parameters(args): Parameters<ListFolderArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let offset = args.offset;
        let request = |path| Request::ListFolder {
            path,
            offset,
            limit: args.limit.clamp(1, MOST),
            sort: SortSpec {
                key: match args.sort {
                    Sort::Name => SortKey::Name,
                    Sort::Extension => SortKey::Ext,
                    Sort::Size => SortKey::Size,
                    Sort::Modified => SortKey::Modified,
                },
                dir: if args.descending {
                    SortDir::Desc
                } else {
                    SortDir::Asc
                },
            },
        };
        result(match self.ask_at(&context, &args.path, request).await {
            Ok(Reply::Folder(folder)) => Ok(self.folder_text(offset, folder)),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "Finds files and folders by name at once, through Hold's index of the drives. It misses what the index leaves out: folders such as AppData, node_modules, .git and those excluded in Hold's settings, and the drives given in not_indexed. Without path, only the fixed drives of the PC are searched: not network or removable drives, nor the files of WSL. Use search_files for all of these: it walks what the index leaves out, with hidden for AppData and .git. Gives neither sizes nor dates.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn search_names(
        &self,
        Parameters(args): Parameters<SearchNamesArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        if let Err(why) = only_a_name("query", &args.query) {
            return result(Err(why));
        }
        let request = |under| Request::SearchNames {
            text: args.query,
            under,
            hidden: args.hidden,
            max: args.limit.clamp(1, MOST),
        };
        let reply = match &args.path {
            Some(path) => {
                self.ask_at(&context, path, |path| request(Some(path)))
                    .await
            }
            None => self.ask(&context, request(None)).await,
        };
        result(match reply {
            Ok(Reply::Names(names)) => Ok(self.names_text(names)),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "Searches a folder by reading the disk: by name, content, size or date, in archives too. Slower than search_names, but it also walks the folders the index leaves out (AppData and .git are hidden: set hidden for them). It stops after timeout_s seconds with what it found. Sizes are in bytes, dates in UTC.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn search_files(
        &self,
        Parameters(args): Parameters<SearchFilesArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let timeout_s = args.timeout_s.clamp(1, LONGEST);
        let rule = match rule(&args) {
            Ok(rule) => rule,
            Err(why) => return result(Err(why)),
        };
        let request = |path: String| Request::SearchFiles {
            rule: Advanced {
                places: Places::Folders(vec![path.into()]),
                ..rule
            },
            max: args.limit.clamp(1, MOST),
            timeout_s,
        };
        result(match self.ask_at(&context, &args.path, request).await {
            Ok(Reply::Files(files)) => Ok(self.files_text(timeout_s, files)),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "Only when the person asks to see it: this brings Hold's window to the front.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn show(
        &self,
        Parameters(args): Parameters<ShowArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let request = |path| Request::Show { path };
        result(match self.ask_at(&context, &args.path, request).await {
            Ok(Reply::Done) => Ok(format!("Hold shows {}", args.path)),
            other => Err(unexpected(other)),
        })
    }
}

#[tool_handler(
    name = "hold",
    instructions = "Hold is the file manager of the person's Windows PC. Every path is absolute, and results write paths as you do: /mnt/c/… and /home/… from WSL, C:\\… from Windows."
)]
impl ServerHandler for Server {}

impl Server {
    /// Hold's reply; what it did not carry out is an error.
    async fn ask(
        &self,
        context: &RequestContext<RoleServer>,
        request: Request,
    ) -> Result<Reply, String> {
        if let Some(client) = context.client_info() {
            // (kept from the first call)
            let _ = self.client.set(client.name);
        }
        let link = self.link.clone();
        let reply = tokio::task::spawn_blocking(move || link.call(request)).await;
        match reply.map_err(|e| format!("hold-mcp failed: {e}"))?? {
            Reply::Failed { message } => Err(message),
            reply => Ok(reply),
        }
    }

    /// Asks what `request` makes of `path`, given as the agent writes it.
    async fn ask_at(
        &self,
        context: &RequestContext<RoleServer>,
        path: &str,
        request: impl FnOnce(String) -> Request,
    ) -> Result<Reply, String> {
        let windows = to_windows(path, &self.caller)?;
        let reply = self.ask(context, request(windows.clone())).await;
        // (Hold's message may name the path)
        reply.map_err(|message| rename(&message, &windows, path))
    }

    fn path(&self, path: &str) -> String {
        to_caller(path, &self.caller)
    }

    fn found(&self, items: Vec<Item>) -> Vec<Found> {
        let found = |item: Item| Found {
            path: self.path(&item.path),
            kind: if item.is_dir { "folder" } else { "file" },
            size: item.size,
            modified: item.modified_ms.and_then(date),
        };
        items.into_iter().map(found).collect()
    }

    fn status_text(&self, status: StatusReply) -> String {
        let drives = status.drives.into_iter().map(|d| Drive {
            root: self.path(&d.root),
            free: d.free,
            total: d.total,
            indexed: d.indexed,
        });
        let panes = status.panes.into_iter().map(|p| Pane {
            folder: self.path(&p.folder),
            active: p.active,
            marked_total: p.marked_total,
            missing: ((p.marked.len() as u32) < p.marked_total).then(|| {
                format!(
                    "Only the first {} marked entries are given.",
                    p.marked.len()
                )
            }),
            marked: p.marked.iter().map(|m| self.path(m)).collect(),
        });
        json(&Status {
            drives: drives.collect(),
            panes: panes.collect(),
        })
    }

    fn folder_text(&self, offset: u32, folder: FolderReply) -> String {
        let end = offset.saturating_add(folder.items.len() as u32);
        json(&Folder {
            total: folder.total,
            next_offset: (!folder.items.is_empty() && end < folder.total).then_some(end),
            items: self.found(folder.items),
        })
    }

    fn names_text(&self, names: NamesReply) -> String {
        let mut missing = Vec::new();
        if names.truncated {
            missing.push(more(names.items.len()));
        }
        if !names.not_indexed.is_empty() {
            missing.push(
                "The drives in not_indexed were not searched: use search_files there.".into(),
            );
        }
        json(&Results {
            missing,
            not_indexed: names.not_indexed.iter().map(|d| self.path(d)).collect(),
            items: self.found(names.items),
        })
    }

    fn files_text(&self, timeout_s: u32, files: FilesReply) -> String {
        let mut missing = Vec::new();
        if files.truncated {
            missing.push(more(files.items.len()));
        }
        if files.timed_out {
            let longer = if timeout_s < LONGEST {
                format!(", or give a longer timeout_s ({LONGEST} at most)")
            } else {
                String::new()
            };
            missing.push(format!(
                "The search was stopped after {timeout_s} s, before its end: search a smaller folder{longer}."
            ));
        }
        if files.unread {
            missing.push(
                "Some folders or files could not be read: results may be missing there.".into(),
            );
        }
        json(&Results {
            missing,
            not_indexed: Vec::new(),
            items: self.found(files.items),
        })
    }
}

#[derive(Serialize)]
struct Status {
    drives: Vec<Drive>,
    /// Left, then right.
    panes: Vec<Pane>,
}

#[derive(Serialize)]
struct Drive {
    root: String,
    #[serde(rename = "free_bytes", skip_serializing_if = "Option::is_none")]
    free: Option<u64>,
    #[serde(rename = "total_bytes", skip_serializing_if = "Option::is_none")]
    total: Option<u64>,
    indexed: bool,
}

#[derive(Serialize)]
struct Pane {
    folder: String,
    active: bool,
    marked_total: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    missing: Option<String>,
    marked: Vec<String>,
}

#[derive(Serialize)]
struct Folder {
    total: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_offset: Option<u32>,
    items: Vec<Found>,
}

#[derive(Serialize)]
struct Results {
    /// What the results lack, in words; what is missing comes first, before a long list.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_indexed: Vec<String>,
    items: Vec<Found>,
}

/// An entry; its name is the end of its path.
#[derive(Serialize)]
struct Found {
    path: String,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<String>,
}

fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|e| e.to_string())
}

fn result(answer: Result<String, String>) -> CallToolResult {
    match answer {
        Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
        Err(why) => CallToolResult::error(vec![ContentBlock::text(why)]),
    }
}

/// Why there is no result: an error, or a reply that is not the request's.
fn unexpected(reply: Result<Reply, String>) -> String {
    match reply {
        Ok(_) => "Hold answered something else than what was asked.".into(),
        Err(why) => why,
    }
}

fn more(given: usize) -> String {
    format!("There are more results than the {given} given: narrow the search to see them.")
}

/// Refuses, for the argument `what`, words that hold a `/`: no name does, so nothing would ever be
/// found. A word with a `\` is Hold's way to look in the whole path.
fn only_a_name(what: &str, words: &str) -> Result<(), String> {
    if words.contains('/') {
        return Err(format!(
            "{what} is matched against names, which hold no /: give the folder in path, and only the name in {what}."
        ));
    }
    Ok(())
}

/// `message` with `path` in the place of `windows`, where `windows` is a whole path, not the start
/// of a longer one (`C:\Program` in `C:\Program Files`): followed by what Hold's messages write
/// after a path. In doubt, Hold's own form stays, which is right too.
fn rename(message: &str, windows: &str, path: &str) -> String {
    let mut out = String::new();
    let mut rest = message;
    while let Some(at) = rest.find(windows) {
        let (before, after) = (&rest[..at], &rest[at + windows.len()..]);
        let starts = !before.ends_with(|c: char| c.is_alphanumeric() || ['\\', '/'].contains(&c));
        let ends = ["", "."].contains(&after) || [" : ", " »"].iter().any(|s| after.starts_with(s));
        out.push_str(before);
        out.push_str(if starts && ends { path } else { windows });
        rest = after;
    }
    out + rest
}

/// The search `args` asks for, its place left out.
fn rule(args: &SearchFilesArgs) -> Result<Advanced, String> {
    only_a_name("name", args.name.as_deref().unwrap_or_default())?;
    // (Hold's bounds are strict, and it takes one)
    let size = match (args.min_size, args.max_size) {
        (Some(_), Some(_)) => {
            return Err(
                "Hold filters on one size: give min_size or max_size, not both, then compare the sizes in the results."
                    .into(),
            );
        }
        (Some(min), None) => min.checked_sub(1).map(SizeRule::Over),
        (None, Some(max)) => max.checked_add(1).map(SizeRule::Under),
        (None, None) => None,
    };
    let content = args.content.as_ref().filter(|text| !text.is_empty());
    let content = content.map(|text| ContentRule {
        text: text.clone(),
        case: args.case_sensitive,
        whole_words: args.whole_words,
        regex: args.regex,
    });
    let since = args.modified_since.as_deref().map(moment).transpose()?;
    // A name alone goes through the index in Hold, which would miss the folders this tool is
    // there to walk; a date that every entry passes makes it walk.
    let since = since.or((content.is_none() && size.is_none()).then_some(i64::MIN));
    Ok(Advanced {
        content,
        size,
        modified: since.map(|ms| DateRule::Since { ms }),
        subfolders: args.subfolders,
        in_archives: args.archives,
        hidden: args.hidden,
        folders: args.folders,
        ..Advanced::named(
            args.name.as_deref().unwrap_or_default(),
            Places::Folders(Vec::new()),
        )
    })
}

/// The Unix milliseconds of an ISO 8601 date, or date and time.
fn moment(text: &str) -> Result<i64, String> {
    let text = text.trim();
    let moment = text.parse::<Timestamp>().or_else(|_| {
        let utc = |local: DateTime| Offset::UTC.to_timestamp(local);
        text.parse().and_then(utc)
    });
    moment.map(Timestamp::as_millisecond).map_err(|_| {
        format!(
            "modified_since must be an ISO 8601 date, like 2026-12-01 or 2026-12-01T08:00:00+01:00: {text:?} is not"
        )
    })
}

/// `ms`, in Unix milliseconds, as an ISO 8601 time in UTC; `None` out of the calendar.
fn date(ms: i64) -> Option<String> {
    let moment = Timestamp::from_millisecond(ms).ok()?;
    Some(moment.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
}

#[cfg(test)]
mod tests;
