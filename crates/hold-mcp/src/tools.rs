//! The tools of the MCP server: each turns its arguments into a request, asks Hold off the async
//! thread, and gives the reply as compact JSON, with what is missing said in words. What went
//! wrong is a result marked `isError`, not a protocol error, so that the model reads it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hold_core::agents::protocol::{
    FilesReply, FolderReply, Item, NamesReply, OnClash, OperationReply, Reply, Request, StatusReply,
};
use hold_core::ops::{CheckFailed, LeftOut, OpId, Tested};
use hold_core::path;
use hold_core::search::{Advanced, ContentRule, DateRule, Places, SizeRule};
use hold_core::sort::{SortDir, SortKey, SortSpec};
use hold_core::state::AgentOpState;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::Offset;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, MetaObject};
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use rmcp::{RoleServer, ServerHandler, tool, tool_handler, tool_router};
use serde::{Deserialize, Serialize};

use crate::link::{ClientName, GivenUp, Link};
use crate::paths::{Caller, child, in_words, item_name, to_caller, to_windows};

mod lookup;
mod organize;
mod pick;
mod rename_many;
mod sizes;
mod sync;
mod tags;

use lookup::{CompareArgs, DuplicatesArgs};
use organize::OrganizeArgs;
use pick::Told;
use rename_many::RenameManyArgs;
use sizes::FolderSizesArgs;
use sync::SyncArgs;
use tags::TagsArgs;

/// The most items of a result, and how many without a `limit`.
const MOST: u32 = 200;
/// The longest search of files, in seconds, and how long without a `timeout_s`.
const LONGEST: u32 = 60;
const TIMEOUT: u32 = 30;
/// How long a tool that starts an operation waits for its end, in seconds, without a `wait_s`: most
/// are over by then, and the agent need not ask again.
const SHORT: u32 = 10;
/// The most names of what an operation made, in the answer of the tool that started it.
const FEW: usize = 20;
/// How many entries are asked at once of a folder read whole: the most Hold gives.
const PAGE: u32 = 1000;

/// Why an operation cannot be undone, as the agent is told.
const NO_BIN: &str =
    "It cannot be undone: there is no recycle bin there to take back what it makes.";
const NO_REDO: &str = "An undo cannot be undone.";
/// Its number may be worth nothing: to Hold, a new connection is another agent.
const LOST: &str = "It was started, but Hold did not say where it stands; if the connection was cut, operation does not know its number any more. Do not start it again before you looked: at what is in the folder, or by asking the person to look in the Agents panel of Hold.";
const NOTHING_DONE: &str = "It only reads: there is nothing to undo.";
const FOR_GOOD: &str = "Once done, it cannot be undone.";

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
    /// The folder, the archive (zip, 7z, rar…) or a folder in it.
    path: String,
    /// next_offset of the previous result.
    #[serde(default)]
    offset: u32,
    #[serde(default = "most")]
    #[schemars(range(min = 1, max = 200))]
    limit: u32,
    /// Folders always come first.
    #[serde(default)]
    sort: Sort,
    /// Z to A, biggest or newest first.
    #[serde(default)]
    descending: bool,
    /// Sizes and dates; by default, only when sorting by size or modified.
    #[serde(default)]
    details: Option<bool>,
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
    /// Sizes and dates; by default, only when searching by size or date.
    #[serde(default)]
    details: Option<bool>,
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
    #[serde(default)]
    path: Option<String>,
    /// In the place of path: the number of an operation, to show what it made.
    #[serde(default)]
    operation: Option<u64>,
}

/// What is done with a name that is taken.
#[derive(Default, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
enum Clash {
    #[default]
    Ask,
    Skip,
    KeepBoth,
}

impl From<Clash> for OnClash {
    fn from(clash: Clash) -> Self {
        match clash {
            Clash::Ask => OnClash::Ask,
            Clash::Skip => OnClash::Skip,
            Clash::KeepBoth => OnClash::KeepBoth,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TransferArgs {
    /// Absolute path of the folder that holds what is taken, for names and match.
    #[serde(default)]
    from: Option<String>,
    /// Patterns of the names of files directly in from, with * and ?, without case: ["*.jpg"].
    /// Never takes folders nor hidden files. *.* takes the names without a dot too.
    #[serde(default, rename = "match")]
    patterns: Vec<String>,
    /// Names of files and folders directly in from.
    #[serde(default)]
    #[schemars(length(max = 10000))]
    names: Vec<String>,
    /// In the place of from: absolute paths of the files and folders, each once, none inside
    /// another.
    #[serde(default)]
    #[schemars(length(max = 10000))]
    sources: Vec<String>,
    /// Absolute path of the folder they go into. It must exist.
    folder: String,
    /// When a name is taken there: ask the person in Hold (the operation waits), skip the item, or
    /// keep_both, under a free name such as "report (2).pdf".
    #[serde(default)]
    on_conflict: Clash,
    /// Seconds to wait for its end, or for a question to the person, 60 at most; 0 answers at once.
    #[serde(default = "short")]
    #[schemars(range(max = 60))]
    wait_s: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenameArgs {
    /// Absolute path of the file or folder.
    path: String,
    /// The new name alone, not a path.
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateFolderArgs {
    /// Absolute path of the new folder.
    path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CompressArgs {
    /// Absolute paths of the files and folders, each once, none inside another.
    #[schemars(length(min = 1, max = 10000))]
    sources: Vec<String>,
    /// Absolute path of the new archive, in a folder that exists. Its extension says the format:
    /// .zip, .7z, .tar.gz or .tar.zst.
    archive: String,
    /// Seconds to wait for its end, or for a question to the person, 60 at most; 0 answers at once.
    #[serde(default = "short")]
    #[schemars(range(max = 60))]
    wait_s: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExtractArgs {
    /// Absolute paths of the archives (zip, 7z, rar, tar.gz…).
    #[schemars(length(min = 1, max = 10000))]
    archives: Vec<String>,
    /// Absolute path of the folder they are extracted into. It must exist.
    folder: String,
    /// When a name is taken there: ask the person in Hold (the operation waits), skip the item, or
    /// keep_both, under a free name such as "report (2).pdf".
    #[serde(default)]
    on_conflict: Clash,
    /// Seconds to wait for its end, or for a question to the person, 60 at most; 0 answers at once.
    #[serde(default = "short")]
    #[schemars(range(max = 60))]
    wait_s: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TestArgs {
    /// Absolute path of the archive (zip, 7z, rar, tar.gz…); of a set in parts, the first.
    archive: String,
    /// Seconds to wait for its end; 0 answers at once.
    #[serde(default = "short")]
    #[schemars(range(max = 60))]
    wait_s: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecycleArgs {
    /// Absolute paths of the files and folders, each once, none inside another.
    #[schemars(length(min = 1, max = 10000))]
    paths: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteArgs {
    /// Absolute paths of the files and folders, each once, none inside another.
    #[schemars(length(min = 1, max = 1000))]
    paths: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OperationArgs {
    /// The number the tool that started it gave.
    operation: u64,
    /// Seconds to wait for its end, or for a question to the person, 60 at most; 0 answers at once.
    #[serde(default = "timeout")]
    #[schemars(range(max = 60))]
    wait_s: u32,
    /// The names of what it made too, 200 at most.
    #[serde(default)]
    names: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OneOperationArgs {
    /// The number the tool that started it gave.
    operation: u64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UndoArgs {
    #[serde(default)]
    operation: Option<u64>,
    #[serde(default)]
    operations: Vec<u64>,
}

/// Has Claude Code load the tool as it starts, not once searched for: the call it saves costs more
/// than its words.
fn upfront() -> MetaObject {
    let mut meta = MetaObject::default();
    meta.0.insert("anthropic/alwaysLoad".into(), true.into());
    meta
}

fn most() -> u32 {
    MOST
}

fn timeout() -> u32 {
    TIMEOUT
}

fn short() -> u32 {
    SHORT
}

fn yes() -> bool {
    true
}

#[tool_router(router = all_tools)]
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
        description = "Lists a folder or an archive, hidden entries included: the names of its folders, then of its files; with details, the size (bytes) and date (UTC) of each. total counts them all; next_offset, when given, is the offset of the next call.",
        meta = upfront(),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_folder(
        &self,
        Parameters(args): Parameters<ListFolderArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let offset = args.offset;
        let by_detail = matches!(args.sort, Sort::Size | Sort::Modified);
        let details = args.details.unwrap_or(by_detail);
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
            Ok(Reply::Folder(folder)) => Ok(self.folder_text(offset, details, folder)),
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
            Ok(Reply::Names(names)) => Ok(self.names_text(args.hidden, names)),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "Searches a folder by reading the disk: by name, content, size or date, in archives too. Slower than search_names, but it also walks the folders the index leaves out (AppData and .git are hidden: set hidden for them). It stops after timeout_s seconds with what it found. Gives the paths; with details, sizes in bytes and dates in UTC too.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn search_files(
        &self,
        Parameters(args): Parameters<SearchFilesArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let timeout_s = args.timeout_s.clamp(1, LONGEST);
        let by_details =
            args.min_size.is_some() || args.max_size.is_some() || args.modified_since.is_some();
        let details = args.details.unwrap_or(by_details);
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
            Ok(Reply::Files(files)) => Ok(self.files_text(timeout_s, details, files)),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "What takes room in a folder: its total size, then its biggest files and folders, each with all it holds, hidden ones included; links are not followed. It reads the disk and stops after timeout_s seconds with what it found.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn folder_sizes(
        &self,
        Parameters(args): Parameters<FolderSizesArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let timeout_s = args.timeout_s.clamp(1, LONGEST);
        let request = |path: String| Request::FolderSizes {
            path,
            depth: args.depth.clamp(1, 3),
            max: args.limit.clamp(1, MOST),
            timeout_s,
        };
        result(match self.ask_at(&context, &args.path, request).await {
            Ok(Reply::Sizes(sizes)) => Ok(self.sizes_text(timeout_s, sizes)),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "Compares two folders, as to check a backup: how many files are equal, and the paths of what differs (only on one side, newer, other size, other contents). A folder on one side only is one path, for all it holds. It changes nothing: copy what is missing after. When it lasts longer than wait_s, it goes on and gives search, its number: call again with it. 2 searches at once.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn compare_folders(
        &self,
        Parameters(args): Parameters<CompareArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        result(self.compared(&context, &args).await)
    }

    #[tool(
        description = "Makes two folders alike, as to bring a backup up to date. Hold compares them, then asks the person once for the whole plan: nothing changes before their yes, and undo takes it back where there is a recycle bin. What no date settles, links and files only online stay as they are, in left_alone. When comparing lasts longer than wait_s, it goes on and gives search, its number: call again with it alone, or the person is never asked.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn sync_folders(
        &self,
        Parameters(args): Parameters<SyncArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        result(self.synced(&context, &args).await)
    }

    #[tool(
        description = "Finds the files with the same content under a folder, by reading them: groups, the most room to free first, with the path and date of each copy, the oldest first. It removes nothing: ask the person which to keep, then recycle; leave those marked leave. When it lasts longer than wait_s, it goes on and gives search, its number: call again with it. 2 searches at once.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn find_duplicates(
        &self,
        Parameters(args): Parameters<DuplicatesArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        result(self.duplicated(&context, &args).await)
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
        let (shown, reply) = match (args.path, args.operation) {
            (Some(path), None) => {
                let request = |path| Request::Show { path };
                let reply = self.ask_at(&context, &path, request).await;
                (path, reply)
            }
            (None, Some(id)) => {
                let request = Request::ShowOperation { id: OpId(id) };
                let reply = self.ask(&context, request).await;
                (format!("operation {id}"), reply)
            }
            _ => return result(Err("Give either path or operation.".into())),
        };
        result(match reply {
            Ok(Reply::Done) => Ok(format!("Hold shows {shown}")),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "Copies files and folders into a folder that exists, in the background: answers once it is over, or after wait_s seconds, with an operation number for operation to follow (32 unfinished at most, beyond it is refused). Give what to take as from with match (a rule, best for many files: {\"from\": \"/a\", \"match\": [\"*.jpg\", \"*.png\"], \"folder\": \"/a/Images\"}) or with names, or as sources. match says how many it took and what it left; made counts what was done, new_names gives the names changed by keep_both, merged how many went into folders already there. Nothing is ever replaced unless the person says so in Hold. Entries of an archive can be copied out (C:\\a.zip\\photos\\x.jpg), all from the same folder of the same archive; copying into the folder the sources are in makes copies beside them.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn copy(
        &self,
        Parameters(args): Parameters<TransferArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let on_conflict = args.on_conflict.into();
        let request = |sources, folder| Request::Copy {
            sources,
            folder,
            on_conflict,
        };
        self.transfer(&context, &args, request).await
    }

    #[tool(
        name = "move",
        description = "Moves files and folders into a folder that exists, in the background: answers once it is over, or after wait_s seconds, with an operation number for operation to follow (32 unfinished at most, beyond it is refused). Give what to take as from with match (a rule, best for many files: {\"from\": \"/a\", \"match\": [\"*.jpg\", \"*.png\"], \"folder\": \"/a/Images\"}) or with names, or as sources. match says how many it took and what it left; made counts what was done, new_names gives the names changed by keep_both, merged how many went into folders already there. Nothing is ever replaced unless the person says so in Hold.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn move_to(
        &self,
        Parameters(args): Parameters<TransferArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let on_conflict = args.on_conflict.into();
        let request = |sources, folder| Request::Move {
            sources,
            folder,
            on_conflict,
        };
        self.transfer(&context, &args, request).await
    }

    #[tool(
        description = "Sorts the files of a folder into folders: the whole job in one call. It makes the folders that are missing, moves the files and waits for the end. Each group sends to folder the files directly in from that match takes (without case; never folders nor hidden files) or that names gives. A file goes to the first group that matches; what no group takes stays. For a rule, do not list from first; for a choice by name, list_folder once, then this. A taken name is never replaced without the person's answer. The answer says how many files each group moved, what is left in from, and what undo takes: no need to look again.",
        meta = upfront(),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn organize(
        &self,
        Parameters(args): Parameters<OrganizeArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        result(self.organized(&context, &args).await)
    }

    #[tool(
        description = "Renames a file or a folder in its folder, in the background: answers once it is over, or after 10 s, with an operation number for operation to follow (32 unfinished at most, beyond it is refused). Refused when the name is taken: nothing is replaced and the person is asked nothing.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn rename(
        &self,
        Parameters(args): Parameters<RenameArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let name = args.name;
        let request = to_windows(&args.path, &self.caller);
        let request = request.map(|path| Request::Rename { path, name });
        self.start(&context, request, How::default()).await
    }

    #[tool(
        description = "Renames many files and folders of one folder in one operation, all of them or none: give renames, or a rule (names or match, with name, ext, find or casing). {\"folder\": \"/a\", \"match\": [\"*.jpg\"], \"name\": \"trip-[C]\", \"digits\": 3}. Refused whole when one name is not allowed or is taken: nothing is replaced and the person is asked nothing. preview gives the new names and renames nothing. Answers once it is over, or after 10 s, with an operation number for operation to follow; one undo takes it all back.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn rename_many(
        &self,
        Parameters(args): Parameters<RenameManyArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        self.renamed(&context, &args).await
    }

    #[tool(
        description = "Makes a folder, and the folders above it that are missing, in the background: answers once it is over, or after 10 s, with an operation number for operation to follow (32 unfinished at most, beyond it is refused). Refused when something has that name; the person is asked nothing.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_folder(
        &self,
        Parameters(args): Parameters<CreateFolderArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let request = to_windows(&args.path, &self.caller);
        let request = request.map(|path| Request::CreateFolder { path });
        self.start(&context, request, How::default()).await
    }

    #[tool(
        description = "Packs files and folders into a new archive, in the background: answers once it is over, or after wait_s seconds, with an operation number for operation to follow (32 unfinished at most, beyond it is refused). Nothing is replaced and the person is asked nothing: when the name is taken, the archive gets a free one, such as \"photos (2).zip\", given in names.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn compress(
        &self,
        Parameters(args): Parameters<CompressArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let request = self
            .both(&args.sources, &args.archive)
            .map(|(sources, archive)| Request::Compress { sources, archive });
        let how = How {
            wait_s: args.wait_s,
            names: Names::First(FEW),
            ..How::default()
        };
        self.start(&context, request, how).await
    }

    #[tool(
        description = "Extracts whole archives into a folder that exists, in the background: answers once it is over, or after wait_s seconds, with an operation number for operation to follow (32 unfinished at most, beyond it is refused). An archive with several items at its root gets a folder of its name there. Nothing is ever replaced unless the person says so in Hold; an archive protected by a password fails.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn extract(
        &self,
        Parameters(args): Parameters<ExtractArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let request = self
            .both(&args.archives, &args.folder)
            .map(|(archives, folder)| Request::Extract {
                archives,
                folder,
                on_conflict: args.on_conflict.into(),
            });
        let how = How {
            wait_s: args.wait_s,
            names: Names::First(FEW),
            ..How::default()
        };
        self.start(&context, request, how).await
    }

    #[tool(
        description = "Reads a whole archive and compares it with what was packed, writing nothing, as before removing the originals. Only the state done proves it good: done_without_proof says what the test cannot tell, and errors what is damaged. One archive a call. Answers once it is over, or after wait_s seconds, with an operation number for operation to follow. An archive protected by a password, or only online, is not tested.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn test_archive(
        &self,
        Parameters(args): Parameters<TestArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let request = to_windows(&args.archive, &self.caller);
        let request = request.map(|archive| Request::TestArchive { archive });
        let how = How {
            wait_s: args.wait_s,
            ..How::not_undoable(NOTHING_DONE)
        };
        self.start(&context, request, how).await
    }

    #[tool(
        description = "The colour tags the person puts on files and folders in Hold: reads them (colors gives the person's own name for each), or changes them with add and remove, only when the person asks. A change is at once, seen in Hold, and undo does not take it back: before gives those of paths that had tags, as they were: the others had none. A tag is Hold's own: it is not in the file.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn tags(
        &self,
        Parameters(args): Parameters<TagsArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        result(self.tagged(&context, args).await)
    }

    #[tool(
        description = "Puts files and folders in the recycle bin, in the background: answers once it is over, or after 10 s, with an operation number for operation to follow (32 unfinished at most, beyond it is refused); undo brings them back. The person is asked nothing. When the bin cannot take one of them (network, WSL, too big), or has no room left for all of them with what it holds, nothing at all is done and the answer names it. One that cannot go at its turn (in use, no right to it, a bin filled since) stays where it is and operation names it; it is never deleted for good instead.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn recycle(
        &self,
        Parameters(args): Parameters<RecycleArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let request = self
            .windows(&args.paths)
            .map(|paths| Request::Recycle { paths });
        self.start(&context, request, How::default()).await
    }

    #[tool(
        description = "Asks the person, in Hold, to delete files and folders for good: nothing is deleted before they allow it, and it cannot be undone. Answers at once: tell the person that Hold waits for their answer, then follow it with operation. It counts among your operations, 32 unfinished at most. Prefer recycle wherever there is a recycle bin.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn delete_permanently(
        &self,
        Parameters(args): Parameters<DeleteArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let request = self.windows(&args.paths);
        let request = request.map(|paths| Request::DeletePermanently { paths });
        self.start(&context, request, How::not_undoable(FOR_GOOD))
            .await
    }

    #[tool(
        description = "Where an operation started by this connection stands: queued, running, waiting for the person, or over, with how many items it made and what it could not do; names lists what it made. Waits up to wait_s seconds for its end, and answers sooner when it needs the person: tell them, for only they can answer, in Hold.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn operation(
        &self,
        Parameters(args): Parameters<OperationArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let names = match args.names {
            true => Names::First(MOST as usize),
            false => Names::No,
        };
        let request = Request::Operation {
            id: OpId(args.operation),
            wait_s: args.wait_s.min(LONGEST),
        };
        result(match self.ask(&context, request).await {
            Ok(Reply::Operation(op)) => Ok(json(&self.stands(op, &names))),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "Stops an operation started by this connection, or withdraws its question to the person. What it did before stays: operation says what, and whether undo can take it back.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn cancel(
        &self,
        Parameters(args): Parameters<OneOperationArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let id = OpId(args.operation);
        result(match self.ask(&context, Request::Cancel { id }).await {
            Ok(Reply::Done) => Ok(format!(
                "Operation {} is being stopped. What it did stays; operation says what.",
                args.operation
            )),
            other => Err(unexpected(other)),
        })
    }

    #[tool(
        description = "Undoes operations started by this connection that are over and said undoable: one by operation, or several by operations, in the order given (as organize gives them in undo). It runs in the background: answers once it is over, or after 10 s (30 s for several) with its number, for operation to follow (32 unfinished at most). Items changed since are left and said; nothing is replaced and the person is asked nothing: no need to look again.",
        meta = upfront(),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn undo(
        &self,
        Parameters(args): Parameters<UndoArgs>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let id = match (args.operation, args.operations.as_slice()) {
            (Some(id), []) => OpId(id),
            (None, several) if !several.is_empty() => {
                return result(self.undone(&context, several).await);
            }
            _ => return result(Err("Give either operation or operations.".into())),
        };
        let how = How::not_undoable(NO_REDO);
        self.start(&context, Ok(Request::Undo { id }), how).await
    }
}

impl Server {
    /// The tools, their schemas without what says nothing to an agent: every session pays for it.
    fn tool_router() -> ToolRouter<Self> {
        let mut tools = Self::all_tools();
        for route in tools.map.values_mut() {
            let schema = Arc::make_mut(&mut route.attr.input_schema);
            plain(schema);
        }
        tools
    }
}

/// Takes out of `schema`, and of all that is in it, what the arguments are read without: the
/// schema's own version, the size of its numbers, and the defaults that are nothing. The names of
/// the arguments are left alone.
fn plain(schema: &mut serde_json::Map<String, serde_json::Value>) {
    use serde_json::Value;
    let nothing = |v: &Value| match v {
        Value::Null | Value::Bool(false) => true,
        Value::Array(all) => all.is_empty(),
        Value::Number(n) => n.as_u64() == Some(0),
        _ => false,
    };
    schema.retain(|key, v| match key.as_str() {
        "$schema" | "format" => false,
        "default" => !nothing(v),
        _ => true,
    });
    if let Some(Value::Object(args)) = schema.get_mut("properties") {
        for arg in args.values_mut().filter_map(Value::as_object_mut) {
            plain(arg);
        }
    }
    for key in ["items", "additionalProperties"] {
        if let Some(Value::Object(inner)) = schema.get_mut(key) {
            plain(inner);
        }
    }
}

#[tool_handler(
    name = "hold",
    instructions = "Hold is the file manager of the person's Windows PC. Paths are absolute, and results write them as you do: /mnt/c/… or /home/… from WSL, C:\\… from Windows. What changes files is an operation that runs in the background, even if the call is interrupted; only this connection can follow, cancel or undo it, and the person, in Hold's Agents panel. Searches and lists start no operation: they answer directly. Nothing is replaced, nor deleted for good, without their answer in Hold."
)]
impl ServerHandler for Server {}

/// Gives its call up as it goes; one that is over does not mind.
struct Leaving(GivenUp);

impl Drop for Leaving {
    fn drop(&mut self) {
        self.0.give_up();
    }
}

impl Server {
    /// Hold's reply; what it did not carry out is an error.
    async fn ask(
        &self,
        context: &RequestContext<RoleServer>,
        request: Request,
    ) -> Result<Reply, String> {
        self.told(context, request).await?
    }

    /// Hold's reply, or its refusal; an error when the link gave neither.
    async fn told(
        &self,
        context: &RequestContext<RoleServer>,
        request: Request,
    ) -> Result<Result<Reply, String>, String> {
        if let Some(client) = context.client_info() {
            // (kept from the first call)
            let _ = self.client.set(client.name);
        }
        let link = self.link.clone();
        // (the client cancels, or this future goes with its connection: the call must not act later)
        let leaving = Leaving(GivenUp::default());
        let given_up = leaving.0.clone();
        let call = tokio::task::spawn_blocking(move || link.call(request, &given_up));
        let reply =
            (context.ct.run_until_cancelled(call).await).ok_or("The call was cancelled.")?;
        Ok(match reply.map_err(|e| format!("hold-mcp failed: {e}"))?? {
            Reply::Failed { message } => Err(in_words(&message, &self.caller)),
            reply => Ok(reply),
        })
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

    /// `paths` as Hold writes them.
    fn windows(&self, paths: &[String]) -> Result<Vec<String>, String> {
        let windows = paths.iter().map(|p| to_windows(p, &self.caller));
        windows.collect()
    }

    fn both(&self, paths: &[String], path: &str) -> Result<(Vec<String>, String), String> {
        Ok((self.windows(paths)?, to_windows(path, &self.caller)?))
    }

    /// Asks for an operation, waits for its end a moment, and says where it stands.
    async fn start(
        &self,
        context: &RequestContext<RoleServer>,
        request: Result<Request, String>,
        how: How,
    ) -> CallToolResult {
        let reply = match request {
            Ok(request) => self.ask(context, request).await,
            Err(why) => Err(why),
        };
        let (id, undoable) = match reply {
            Ok(Reply::Started { id, undoable }) => (id, undoable),
            other => return result(Err(unexpected(other))),
        };
        let wait_s = how.wait_s.min(LONGEST);
        let stands = match self.ask(context, Request::Operation { id, wait_s }).await {
            Ok(Reply::Operation(op)) => Ok(self.stands(op, &how.names)),
            other => Err(unexpected(other)),
        };
        let note = (!undoable).then_some(how.not_undoable);
        // (it was started: an error would have it asked again)
        result(Ok(match stands {
            Ok(stands) => json(&Started {
                matched: how.told,
                stands,
                note,
            }),
            Err(_) => json(&Lost {
                matched: how.told,
                operation: id.0,
                undoable,
                note,
                unknown: LOST,
            }),
        }))
    }

    /// Starts a copy or a move of what `args` takes.
    async fn transfer(
        &self,
        context: &RequestContext<RoleServer>,
        args: &TransferArgs,
        request: impl FnOnce(Vec<String>, String) -> Request,
    ) -> CallToolResult {
        let picked = async {
            let folder = to_windows(&args.folder, &self.caller)?;
            let (sources, told) = self.sources(context, args).await?;
            Ok::<_, String>((sources, folder, told))
        };
        let (sources, folder, told) = match picked.await {
            Ok(picked) => picked,
            Err(why) => return result(Err(why)),
        };
        let names = sources.iter().map(|p| bare_name(p));
        let how = How {
            wait_s: args.wait_s,
            names: Names::Changed {
                sources: names.collect(),
                folder: folder.clone().into(),
            },
            told,
            ..How::default()
        };
        self.start(context, Ok(request(sources, folder)), how).await
    }

    /// The paths, as Hold writes them, of what `args` takes, and what its rule says of it.
    async fn sources(
        &self,
        context: &RequestContext<RoleServer>,
        args: &TransferArgs,
    ) -> Result<(Vec<String>, Option<Told>), String> {
        let by_name = !args.names.is_empty() || !args.patterns.is_empty();
        let from = match &args.from {
            None if !by_name && !args.sources.is_empty() => {
                return Ok((self.windows(&args.sources)?, None));
            }
            Some(from) if by_name && args.sources.is_empty() => from,
            _ => return Err("Give either from with match or names, or sources.".into()),
        };
        pick::check(&args.patterns)?;
        let folder = to_windows(from, &self.caller)?;
        let named = args.names.iter();
        let named = named.map(|name| child(&folder, name, &self.caller));
        let named = named.collect::<Result<Vec<_>, _>>()?;
        if args.patterns.is_empty() {
            return Ok((named, None));
        }
        let items = self.whole_folder(context, from).await?;
        let (sources, told) =
            pick::choose(&items, &args.patterns, (&args.names, named), &self.caller)?;
        Ok((sources, Some(told)))
    }

    /// Every entry of `folder`, given as the agent writes it. Hold reads it again for each part:
    /// what changes meanwhile is refused, rather than a rule applied to a part of it.
    async fn whole_folder(
        &self,
        context: &RequestContext<RoleServer>,
        folder: &str,
    ) -> Result<Vec<Item>, String> {
        const CHANGED: &str =
            "The folder changed while it was read: nothing was started. Try again.";
        let mut items: Vec<Item> = Vec::new();
        let mut total = None;
        loop {
            // (each part begins with the last entry of the one before: had something gone or come
            // above it, another would be there)
            let offset = items.len().saturating_sub(1) as u32;
            let request = |path| Request::ListFolder {
                path,
                offset,
                limit: PAGE,
                sort: SortSpec::default(),
            };
            let part = match self.ask_at(context, folder, request).await {
                Ok(Reply::Folder(part)) => part,
                other => return Err(unexpected(other)),
            };
            let whole = part.total as usize;
            if *total.get_or_insert(whole) != whole {
                return Err(CHANGED.into());
            }
            if let Some(last) = items.pop()
                && part
                    .items
                    .first()
                    .is_none_or(|first| first.path != last.path)
            {
                return Err(CHANGED.into());
            }
            let before = items.len();
            items.extend(part.items);
            if items.len() <= before + 1 || items.len() >= whole {
                let paths: HashSet<&str> = items.iter().map(|i| i.path.as_str()).collect();
                if paths.len() != whole || items.len() != whole {
                    return Err(CHANGED.into());
                }
                return Ok(items);
            }
        }
    }

    fn path(&self, path: &str) -> String {
        to_caller(path, &self.caller)
    }

    fn found(&self, items: Vec<Item>) -> Vec<Found> {
        let found = |item: Item| Found {
            path: self.path(&item.path),
            kind: kind(&item),
            size: item.size,
            modified: item.modified_ms.and_then(date),
        };
        items.into_iter().map(found).collect()
    }

    fn stands(&self, op: OperationReply, names: &Names) -> Operation {
        // (what is about the whole operation has no name)
        let nothing =
            op.errors.iter().any(|e| e.name.is_empty()) && op.results_total == 0 && !op.undoable;
        let (state, meaning) = match op.state {
            AgentOpState::Approval => (
                "waiting_for_the_person",
                "Nothing is done yet: the person must allow it in Hold. Tell them, and ask again once they have answered.",
            ),
            AgentOpState::Asking => (
                "waiting_for_the_person",
                "It is stopped on a question that only the person can answer, in Hold (a name taken, not enough room). Tell them, and ask again once they have answered.",
            ),
            AgentOpState::Refused => (
                "refused",
                "The person said no in Hold: nothing was done. Do not ask again unless they want it.",
            ),
            AgentOpState::Waiting => ("queued", "It starts once the disks it uses are free."),
            AgentOpState::Running => ("running", "It is under way."),
            AgentOpState::Cancelled => (
                "stopped",
                "It was stopped before its end: what it did before stays.",
            ),
            AgentOpState::Failed if nothing => ("failed", "Nothing was done: errors says why."),
            AgentOpState::Failed => (
                "done_with_errors",
                "It is over, but the items in errors were not done.",
            ),
            AgentOpState::Done if op.undone => ("done", "It is over, and was undone since."),
            AgentOpState::Done => ("done", "It is over, without error."),
        };
        let left_out = self.left_out(&op.left_out);
        let (state, meaning) = match op.state {
            AgentOpState::Done if !op.undone && !left_out.is_empty() => (
                "done_with_items_left_out",
                "It is over, but not everything is in it: left_out says what is missing. Tell the person before removing any original.",
            ),
            AgentOpState::Failed | AgentOpState::Cancelled if op.tested.is_some() => (
                state,
                "The archive was not found good: it is damaged, could not be read, or not to its end. Do not rely on it.",
            ),
            AgentOpState::Done if op.tested.is_some_and(|t| !proves(t)) => (
                "done_without_proof",
                "The archive was read to its end without error, but that does not prove it good: left_out says why. Tell the person before removing any original.",
            ),
            _ => (state, meaning),
        };
        let left_out = match (op.state, op.tested) {
            (AgentOpState::Done, Some(tested)) => not_proven(tested),
            _ => left_out,
        };
        let errors = op.errors.into_iter().take(MOST as usize).map(|e| NotDone {
            item: (!e.name.is_empty()).then(|| item_name(&e.name, &self.caller)),
            why: match e.check {
                Some(CheckFailed::Differs) => "The copy differs from the original.".into(),
                Some(CheckFailed::Unreadable) => {
                    format!("The copy could not be read back. {}", e.message)
                        .trim_end()
                        .into()
                }
                None => in_words(&e.message, &self.caller),
            },
        });
        let errors: Vec<_> = errors.collect();
        let mut missing = Vec::new();
        if (errors.len() as u32) < op.errors_total {
            missing.push(format!(
                "Only the first {} of {} errors are given.",
                errors.len(),
                op.errors_total
            ));
        }
        let over = !matches!(
            op.state,
            AgentOpState::Approval
                | AgentOpState::Asking
                | AgentOpState::Waiting
                | AgentOpState::Running
        );
        let results: Vec<String> = op.results.iter().map(|p| self.path(p)).collect();
        let mut made = Made::default();
        match names {
            Names::No => {}
            Names::First(most) => {
                let given = &results[..results.len().min(*most)];
                if (given.len() as u32) < op.results_total {
                    missing.push(format!(
                        "Only the first {} of {} names are given.",
                        given.len(),
                        op.results_total
                    ));
                }
                made = Made::of(given);
            }
            Names::Changed { sources, folder } => {
                // (a folder copied onto one of its name fills it: what goes in has its own name)
                let in_folder = |path: &String| {
                    path::parent(Path::new(path)).is_some_and(|above| path::same(&above, folder))
                };
                let (top, deeper): (Vec<_>, Vec<_>) = op.results.iter().partition(|p| in_folder(p));
                made.merged = deeper.len();
                let new = top.iter().filter(|p| !sources.contains(&bare_name(p)));
                let new: Vec<_> = new.map(|p| self.path(p)).collect();
                if (results.len() as u32) < op.results_total {
                    missing.push(format!(
                        "new_names and merged are about the first {} of the {} items made.",
                        results.len(),
                        op.results_total
                    ));
                }
                if new.len() > MOST as usize {
                    missing.push(format!("Only the first {MOST} of new_names are given."));
                }
                let new = new.iter().take(MOST as usize);
                made.new_names = new.map(|p| last_name(p).to_string()).collect();
            }
        }
        // (what goes to the bin, or is deleted, makes nothing)
        let counted = op.results_total > 0 || (over && matches!(names, Names::Changed { .. }));
        Operation {
            operation: op.id.0,
            state,
            // (« done » alone says it)
            meaning: (state != "done" || op.undone).then_some(meaning),
            percent: (!over).then_some(op.percent),
            undoable: op.undoable,
            made: counted.then_some(op.results_total),
            files_read: op.tested.map(|t| t.files),
            names: made,
            missing,
            left_out,
            errors,
        }
    }

    /// What an operation left out without an error, in sentences.
    fn left_out(&self, left: &LeftOut) -> Vec<String> {
        let mut said = Vec::new();
        if left.links > 0 {
            let named = left.links_named.iter().map(|n| item_name(n, &self.caller));
            let named = named.collect::<Vec<_>>().join(", ");
            let (links, were) = match left.links {
                1 => ("link", "was"),
                _ => ("links", "were"),
            };
            let first = match (left.links_named.len() as u64) < left.links {
                true => ", the first",
                false => "",
            };
            said.push(format!(
                "{} {links} (symbolic links or junctions) {were} left out, with what they lead to{first}: {named}.",
                left.links
            ));
        }
        match left.skipped {
            0 => {}
            1 => said.push("1 item was skipped, its name being taken.".into()),
            n => said.push(format!("{n} items were skipped, their names being taken.")),
        }
        said.extend(left.no_streams.clone());
        said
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

    fn folder_text(&self, offset: u32, details: bool, folder: FolderReply) -> String {
        let end = offset.saturating_add(folder.items.len() as u32);
        let next_offset = (!folder.items.is_empty() && end < folder.total).then_some(end);
        let name = |item: &Item| item_name(&item.name, &self.caller);
        let entries = if details {
            let items = folder.items.iter().map(|item| Detailed {
                name: name(item),
                kind: kind(item),
                size: item.size,
                modified: item.modified_ms.and_then(date),
            });
            Entries::Detailed {
                items: items.collect(),
            }
        } else {
            let (folders, files): (Vec<_>, Vec<_>) = folder.items.iter().partition(|i| i.is_dir);
            Entries::Names {
                folders: folders.into_iter().map(name).collect(),
                files: files.into_iter().map(name).collect(),
            }
        };
        json(&Folder {
            total: folder.total,
            next_offset,
            entries,
        })
    }

    fn names_text(&self, hidden: bool, names: NamesReply) -> String {
        let mut missing = Vec::new();
        if names.truncated {
            missing.push(more(names.items.len()));
        }
        if !names.not_indexed.is_empty() {
            missing.push(
                "The drives in not_indexed were not searched: use search_files there.".into(),
            );
        }
        // (said each time: an agent that doubts walks the whole disk to be sure)
        missing.push(format!(
            "The index leaves out AppData, node_modules, .git, the caches that programs mark as such (CACHEDIR.TAG, as Cargo's target) and the folders excluded in Hold's settings{}. search_files is only worth it for these.",
            if hidden { "" } else { ", and hidden entries need hidden" }
        ));
        json(&Results {
            missing,
            not_indexed: names.not_indexed.iter().map(|d| self.path(d)).collect(),
            items: self.found(names.items),
        })
    }

    fn files_text(&self, timeout_s: u32, details: bool, files: FilesReply) -> String {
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
        if details {
            return json(&Results {
                missing,
                not_indexed: Vec::new(),
                items: self.found(files.items),
            });
        }
        let (folders, files): (Vec<_>, Vec<_>) = files.items.iter().partition(|i| i.is_dir);
        let paths = |items: Vec<&Item>| items.into_iter().map(|i| self.path(&i.path)).collect();
        json(&Paths {
            missing,
            folders: paths(folders),
            files: paths(files),
        })
    }
}

/// How the answer of a tool that starts an operation is made.
struct How {
    /// Why it cannot be undone, when it cannot.
    not_undoable: &'static str,
    wait_s: u32,
    names: Names,
    /// What the rule of a copy or a move took.
    told: Option<Told>,
}

impl Default for How {
    fn default() -> Self {
        Self::not_undoable(NO_BIN)
    }
}

impl How {
    fn not_undoable(why: &'static str) -> Self {
        Self {
            not_undoable: why,
            wait_s: SHORT,
            names: Names::No,
            told: None,
        }
    }
}

/// Which names of what an operation made are given.
enum Names {
    No,
    /// The first ones.
    First(usize),
    /// Those of the items made in `folder` that none of the `sources`, in lower case, has.
    Changed {
        sources: HashSet<String>,
        folder: PathBuf,
    },
}

/// An operation just started.
#[derive(Serialize)]
struct Started {
    #[serde(rename = "match", skip_serializing_if = "Option::is_none")]
    matched: Option<Told>,
    #[serde(flatten)]
    stands: Operation,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'static str>,
}

/// An operation just started, when Hold did not say where it stands.
#[derive(Serialize)]
struct Lost {
    #[serde(rename = "match", skip_serializing_if = "Option::is_none")]
    matched: Option<Told>,
    operation: u64,
    undoable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'static str>,
    unknown: &'static str,
}

/// What an operation made: names in one folder, or whole paths.
#[derive(Default, Serialize)]
struct Made {
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    names: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    results: Vec<String>,
    /// How many went into folders that were there already, under the same name as a source.
    #[serde(skip_serializing_if = "pick::is_zero")]
    merged: usize,
    /// The names that no source had.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    new_names: Vec<String>,
}

impl Made {
    fn of(paths: &[String]) -> Self {
        let folder = |path: &String| path[..path.len() - last_name(path).len()].to_string();
        let first = paths.first().map(folder);
        // (a root has no name)
        let one = paths
            .iter()
            .all(|p| Some(folder(p)) == first && !last_name(p).is_empty());
        if one {
            Self {
                names: paths.iter().map(|p| last_name(p).to_string()).collect(),
                folder: first,
                ..Self::default()
            }
        } else {
            Self {
                results: paths.to_vec(),
                ..Self::default()
            }
        }
    }
}

#[derive(Serialize)]
struct Operation {
    operation: u64,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    meaning: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    percent: Option<u8>,
    undoable: bool,
    /// How many items it made.
    #[serde(skip_serializing_if = "Option::is_none")]
    made: Option<u32>,
    /// How many files a test of an archive read.
    #[serde(skip_serializing_if = "Option::is_none")]
    files_read: Option<u64>,
    #[serde(flatten)]
    names: Made,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<String>,
    /// What it did not do, without an error.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left_out: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    errors: Vec<NotDone>,
}

/// An item an operation did not do; without a name, the whole operation.
#[derive(Serialize)]
struct NotDone {
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<String>,
    why: String,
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
    #[serde(flatten)]
    entries: Entries,
}

/// The entries of a folder, by their names: the agent knows the folder.
#[derive(Serialize)]
#[serde(untagged)]
enum Entries {
    Names {
        folders: Vec<String>,
        files: Vec<String>,
    },
    Detailed {
        items: Vec<Detailed>,
    },
}

#[derive(Serialize)]
struct Detailed {
    name: String,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<String>,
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

/// What a search of files found, by its paths alone.
#[derive(Serialize)]
struct Paths {
    /// As in [`Results`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    folders: Vec<String>,
    files: Vec<String>,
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

fn kind(item: &Item) -> &'static str {
    if item.is_dir { "folder" } else { "file" }
}

/// Whether a test of an archive without error proves them good.
fn proves(tested: Tested) -> bool {
    tested.files > 0 && !tested.unverified && !tested.open_ended && tested.unread == 0
}

/// What a test without error does not tell.
fn not_proven(tested: Tested) -> Vec<String> {
    let mut said: Vec<String> = Vec::new();
    if tested.files == 0 {
        said.push("There was no file to read.".into());
    }
    if tested.unverified {
        said.push(
            "Its format keeps no checksum: whether its files are those packed is not known.".into(),
        );
    }
    if tested.open_ended {
        said.push("It does not say where it ends: files may be missing after the last.".into());
    }
    if tested.unread > 0 {
        said.push(format!(
            "{} of its items were not read: links, or names Windows cannot hold.",
            tested.unread
        ));
    }
    said
}

/// The name at the end of `path`, as the agent writes it.
fn last_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The name of the item at `path`, as Hold writes it, to compare: in lower case.
fn bare_name(path: &str) -> String {
    last_name(path.trim_end_matches(['/', '\\'])).to_lowercase()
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
