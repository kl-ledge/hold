//! The tools, called as an MCP client does, over a stream in memory, against a link that keeps
//! what it is asked and answers what the test says.

use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use hold_core::agents::protocol::{
    Aside, AsideWhy, ComparedReply, DiffKind, Difference, DriveInfo, DuplicateCopy, DuplicateGroup,
    DuplicatesReply, LookupKind, NewName, NewNames, PaneInfo, Renaming, SizedItem, SizesReply,
    SyncMode, SyncReply, TaggedItem,
};
use hold_core::multi_rename::{Casing, RenameMask};
use hold_core::ops::{Failure, LeftOut, Tested};
use hold_core::tags::TagColor;
use rmcp::ServiceExt;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::*;

const LONG: Duration = Duration::from_secs(20);

/// Gives each request to the test, and answers in turn.
struct Told {
    asked: Mutex<Sender<Request>>,
    answers: Mutex<Vec<Result<Reply, String>>>,
}

impl Link for Told {
    fn call(&self, request: Request, _: &GivenUp) -> Result<Reply, String> {
        self.asked.lock().unwrap().send(request).unwrap();
        let mut answers = self.answers.lock().unwrap();
        match answers.is_empty() {
            true => Err("nothing more to say".into()),
            false => answers.remove(0),
        }
    }
}

fn ubuntu() -> Caller {
    Caller::Wsl {
        distro: Some("Ubuntu".into()),
    }
}

fn initialize(client: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": {"name": client, "version": "1"},
    }})
}

/// Sends `messages` once initialized, and gives the results of those that have an id.
fn talk(server: Server, client: &str, messages: &[Value]) -> Vec<Value> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let talk = async {
        let (ours, theirs) = tokio::io::duplex(1 << 20);
        let serving = tokio::spawn(async move {
            let running = server.serve(theirs).await.unwrap();
            running.waiting().await.unwrap();
        });
        let (reader, mut writer) = tokio::io::split(ours);
        let mut lines = BufReader::new(reader).lines();
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        let mut results = Vec::new();
        for message in [&initialize(client), &ready].into_iter().chain(messages) {
            let line = format!("{message}\n");
            writer.write_all(line.as_bytes()).await.unwrap();
            if message.get("id").is_some() {
                let line = lines.next_line().await.unwrap().unwrap();
                results.push(serde_json::from_str(&line).unwrap());
            }
        }
        serving.abort();
        results.split_off(1)
    };
    let results = runtime.block_on(async { tokio::time::timeout(LONG, talk).await });
    results.expect("the server did not answer")
}

fn call(tool: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": tool, "arguments": arguments}})
}

struct Called {
    /// What Hold was asked.
    asked: Option<Request>,
    error: bool,
    text: String,
}

impl Called {
    fn json(&self) -> Value {
        assert!(!self.error, "{}", self.text);
        serde_json::from_str(&self.text).unwrap()
    }
}

fn server(caller: Caller, answer: Result<Reply, String>) -> (Server, Receiver<Request>) {
    let (tell, asked) = mpsc::channel();
    let link = Told {
        asked: Mutex::new(tell),
        answers: Mutex::new(vec![answer]),
    };
    (
        Server::new(caller, Arc::new(link), ClientName::default()),
        asked,
    )
}

fn called_by(
    caller: Caller,
    tool: &str,
    arguments: Value,
    answer: Result<Reply, String>,
) -> Called {
    let (server, asked) = server(caller, answer);
    let result = talk(server, "test", &[call(tool, arguments)]).remove(0);
    let result = &result["result"];
    Called {
        asked: asked.try_recv().ok(),
        error: result["isError"] == true,
        text: result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("no text: {result}"))
            .into(),
    }
}

/// Calls `tool` from WSL, on Ubuntu.
fn called(tool: &str, arguments: Value, answer: Reply) -> Called {
    called_by(ubuntu(), tool, arguments, Ok(answer))
}

/// Calls `tool` from WSL, on Ubuntu; Hold gives `answers` in turn. What it was asked, and the
/// result, or the error.
fn talked(tool: &str, args: Value, answers: Vec<Reply>) -> (Vec<Request>, Result<Value, String>) {
    let (tell, asked) = mpsc::channel();
    let link = Told {
        asked: Mutex::new(tell),
        answers: Mutex::new(answers.into_iter().map(Ok).collect()),
    };
    let server = Server::new(ubuntu(), Arc::new(link), ClientName::default());
    let answer = talk(server, "test", &[call(tool, args)]).remove(0);
    let result = &answer["result"];
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    let said = match result["isError"] == true {
        true => Err(text.to_string()),
        false => Ok(serde_json::from_str(text).unwrap()),
    };
    (asked.try_iter().collect(), said)
}

fn file(path: &str) -> Item {
    Item {
        path: path.into(),
        name: path.rsplit('\\').next().unwrap().into(),
        is_dir: false,
        size: Some(5),
        modified_ms: Some(1_766_570_400_500),
        hidden: Some(false),
    }
}

fn folder(path: &str) -> Item {
    Item {
        is_dir: true,
        size: None,
        modified_ms: None,
        ..file(path)
    }
}

#[test]
fn the_tools_are_listed_with_their_words() {
    let (server, _asked) = server(Caller::Windows, Ok(Reply::Done));
    let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let listed = talk(server, "test", &[list]).remove(0);
    let tools = listed["result"]["tools"].as_array().unwrap();
    let tool = |name: &str| {
        let found = tools.iter().find(|t| t["name"] == name);
        found.unwrap_or_else(|| panic!("no {name}: {listed}"))
    };
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "cancel",
            "compare_folders",
            "compress",
            "copy",
            "create_folder",
            "delete_permanently",
            "extract",
            "find_duplicates",
            "folder_sizes",
            "list_folder",
            "move",
            "operation",
            "organize",
            "recycle",
            "rename",
            "rename_many",
            "search_files",
            "search_names",
            "show",
            "status",
            "sync_folders",
            "tags",
            "test_archive",
            "undo"
        ]
    );
    // (the words of these are paid by every session: the others wait to be searched for)
    for t in tools {
        let upfront = t["_meta"]["anthropic/alwaysLoad"] == true;
        let name = t["name"].as_str().unwrap();
        assert_eq!(
            upfront,
            ["organize", "list_folder", "undo"].contains(&name),
            "{name}"
        );
    }
    // no agent is offered to replace
    for t in tools {
        let schema = t["inputSchema"].to_string().to_lowercase();
        assert!(!schema.contains("replace"), "{schema}");
    }
    let rule = &tool("organize")["inputSchema"]["properties"]["on_conflict"];
    assert_eq!(rule["enum"], json!(["ask", "skip", "keep_both"]), "{rule}");
    for name in ["copy", "move", "extract"] {
        let rule = &tool(name)["inputSchema"]["properties"]["on_conflict"];
        assert_eq!(rule["enum"], json!(["ask", "skip", "keep_both"]), "{rule}");
        assert_eq!(rule["default"], "ask");
        let words = tool(name)["description"].as_str().unwrap();
        assert!(words.contains("Nothing is ever replaced unless the person"));
    }
    // (true: it does more than add)
    for (name, destructive) in [
        ("copy", false),
        ("extract", false),
        ("compress", false),
        ("create_folder", false),
        ("cancel", false),
        ("move", true),
        ("rename", true),
        ("recycle", true),
        ("delete_permanently", true),
        ("undo", true),
    ] {
        let hints = &tool(name)["annotations"];
        assert_eq!(hints["readOnlyHint"], false, "{name}");
        assert_eq!(hints["destructiveHint"], destructive, "{name}");
        assert_eq!(hints["idempotentHint"], name == "cancel", "{name}");
    }
    for name in [
        "copy",
        "move",
        "rename",
        "create_folder",
        "compress",
        "extract",
        "recycle",
        "undo",
    ] {
        let words = tool(name)["description"].as_str().unwrap();
        assert!(words.contains("in the background"), "{name}");
        assert!(words.contains("for operation to follow"), "{name}");
    }
    // (every tool that starts one, and what hold-core refuses past)
    let limit = format!("{} unfinished", hold_core::state::AGENT_OPS);
    for name in [
        "copy",
        "move",
        "rename",
        "create_folder",
        "compress",
        "extract",
        "recycle",
        "delete_permanently",
        "undo",
    ] {
        let words = tool(name)["description"].as_str().unwrap();
        assert!(words.contains(&limit), "{name}");
    }
    let wait = &tool("operation")["inputSchema"]["properties"]["wait_s"];
    assert_eq!(
        (&wait["maximum"], &wait["default"]),
        (&json!(60), &json!(30))
    );
    assert_eq!(
        tool("show")["description"],
        "Only when the person asks to see it: this brings Hold's window to the front."
    );
    for name in [
        "status",
        "list_folder",
        "search_names",
        "search_files",
        "operation",
    ] {
        assert_eq!(tool(name)["annotations"]["readOnlyHint"], true, "{name}");
    }
    let names = tool("search_names")["description"].as_str().unwrap();
    for word in [
        "AppData",
        "node_modules",
        ".git",
        "settings",
        "search_files",
        "network",
        "removable",
        "WSL",
        "hidden",
    ] {
        assert!(names.contains(word), "{word}");
    }
    let schema = &tool("list_folder")["inputSchema"];
    assert_eq!(schema["required"], json!(["path"]));
    assert_eq!(schema["properties"]["limit"]["default"], 200);
    assert_eq!(schema["properties"]["limit"]["maximum"], 200);
    let schema = &tool("search_files")["inputSchema"];
    assert_eq!(schema["required"], json!(["path"]));
    assert_eq!(schema["properties"]["timeout_s"]["default"], 30);
}

/// What a schema says for nothing goes, the arguments' names and what limits them stay.
#[test]
fn a_schema_is_plain_and_keeps_its_arguments() {
    let mut schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {
            "format": { "type": "string", "enum": ["zip"], "default": "zip" },
            "default": { "type": "integer", "format": "uint32", "minimum": 1, "default": 0 },
            "wait": { "type": "boolean", "default": true },
            "groups": {
                "type": "array",
                "default": [],
                "items": {
                    "type": "object",
                    "properties": { "names": { "type": "array", "default": [] } },
                    "required": ["names"]
                }
            }
        },
        "required": ["format"]
    });
    plain(schema.as_object_mut().unwrap());
    assert_eq!(
        schema,
        json!({
            "type": "object",
            "properties": {
                "format": { "type": "string", "enum": ["zip"], "default": "zip" },
                "default": { "type": "integer", "minimum": 1 },
                "wait": { "type": "boolean", "default": true },
                "groups": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": { "names": { "type": "array" } },
                        "required": ["names"]
                    }
                }
            },
            "required": ["format"]
        })
    );
    // (those the server gives)
    for tool in Server::tool_router().list_all() {
        let schema = serde_json::to_value(&tool.input_schema).unwrap();
        let text = schema.to_string();
        // (`plain` does not go into these)
        for part in ["\"$schema\"", "\"$defs\"", "\"anyOf\"", "\"format\":\"uint"] {
            assert!(!text.contains(part), "{}: {part}", tool.name);
        }
    }
}

#[test]
fn the_client_names_itself() {
    let (server, _asked) = server(Caller::Windows, Ok(Reply::Done));
    let client = server.client.clone();
    talk(
        server,
        "claude-code",
        &[call("show", json!({"path": r"C:\a"}))],
    );
    assert_eq!(client.get().map(String::as_str), Some("claude-code"));
}

#[test]
fn status_writes_every_path_as_the_caller() {
    let c = called(
        "status",
        json!({}),
        Reply::Status(StatusReply {
            drives: vec![DriveInfo {
                root: r"C:\".into(),
                free: Some(1),
                total: None,
                indexed: true,
            }],
            panes: vec![PaneInfo {
                folder: r"\\wsl.localhost\Ubuntu\home".into(),
                active: true,
                marked: vec![r"\\wsl$\Ubuntu\home\a".into(), r"C:\b".into()],
                marked_total: 3,
            }],
        }),
    );
    assert_eq!(c.asked, Some(Request::Status));
    assert_eq!(
        c.json(),
        json!({
            "drives": [{"root": "/mnt/c", "free_bytes": 1, "indexed": true}],
            "panes": [{
                "folder": "/home",
                "active": true,
                "marked_total": 3,
                "missing": "Only the first 2 marked entries are given.",
                "marked": ["/home/a", "/mnt/c/b"],
            }],
        })
    );
}

#[test]
fn a_folder_is_listed_by_parts() {
    let page = |items: Vec<Item>, total| Reply::Folder(FolderReply { items, total });
    let c = called(
        "list_folder",
        json!({"path": "/mnt/c/x", "offset": 10, "limit": 2, "sort": "modified", "descending": true}),
        page(vec![folder(r"C:\x\sous"), file(r"C:\x\a.txt")], 13),
    );
    assert_eq!(
        c.asked,
        Some(Request::ListFolder {
            path: r"C:\x".into(),
            offset: 10,
            limit: 2,
            sort: SortSpec {
                key: SortKey::Modified,
                dir: SortDir::Desc,
            },
        })
    );
    assert_eq!(
        c.json(),
        json!({
            "total": 13,
            "next_offset": 12,
            "items": [
                {"name": "sous", "type": "folder"},
                {"name": "a.txt", "type": "file", "size": 5, "modified": "2025-12-24T10:00:00Z"},
            ],
        })
    );

    // names alone, unless asked otherwise; as Linux writes them
    let own = r"\\wsl.localhost\Ubuntu\h\";
    let some = || {
        let odd = format!("{own}a\u{f03a}b");
        page(vec![folder(&format!("{own}sous")), file(&odd)], 2)
    };
    let c = called("list_folder", json!({"path": "/h"}), some());
    assert_eq!(
        c.json(),
        json!({"total": 2, "folders": ["sous"], "files": ["a:b"]})
    );
    for (args, detailed) in [
        (json!({"path": "/h", "details": true}), true),
        (json!({"path": "/h", "sort": "size"}), true),
        (
            json!({"path": "/h", "sort": "size", "details": false}),
            false,
        ),
    ] {
        let json = called("list_folder", args, some()).json();
        assert_eq!(json.get("items").is_some(), detailed, "{json}");
    }

    // the last part, and one past the end
    for (offset, items) in [(0, vec![file(r"C:\x\a")]), (9, Vec::new())] {
        let args = json!({"path": "/mnt/c/x", "offset": offset});
        let c = called("list_folder", args, page(items, 1));
        assert_eq!(c.json().get("next_offset"), None);
    }
}

#[test]
fn a_limit_left_out_or_too_big_is_200() {
    for args in [
        json!({"path": "/mnt/c"}),
        json!({"path": "/mnt/c", "limit": 5000}),
    ] {
        let empty = Reply::Folder(FolderReply {
            items: Vec::new(),
            total: 0,
        });
        let asked = called("list_folder", args, empty).asked;
        let expected = Request::ListFolder {
            path: r"C:\".into(),
            offset: 0,
            limit: 200,
            sort: SortSpec::default(),
        };
        assert_eq!(asked, Some(expected));
    }
}

#[test]
fn names_say_what_they_miss() {
    let c = called(
        "search_names",
        json!({"query": "facture *.pdf", "path": "/home/moi", "hidden": true, "limit": 1}),
        Reply::Names(NamesReply {
            items: vec![Item {
                size: None,
                modified_ms: None,
                ..file(r"\\wsl.localhost\Ubuntu\home\moi\a.pdf")
            }],
            truncated: true,
            not_indexed: vec![r"D:\".into()],
        }),
    );
    assert_eq!(
        c.asked,
        Some(Request::SearchNames {
            text: "facture *.pdf".into(),
            under: Some(r"\\wsl.localhost\Ubuntu\home\moi".into()),
            hidden: true,
            max: 1,
        })
    );
    let json = c.json();
    assert_eq!(json["missing"].as_array().unwrap().len(), 3, "{json}");
    assert_eq!(json["not_indexed"], json!(["/mnt/d"]));
    assert_eq!(
        json["items"],
        json!([{"path": "/home/moi/a.pdf", "type": "file"}])
    );

    // everywhere, with nothing missing
    let whole = Reply::Names(NamesReply {
        items: Vec::new(),
        truncated: false,
        not_indexed: Vec::new(),
    });
    let c = called("search_names", json!({"query": "a"}), whole);
    assert_eq!(
        c.asked,
        Some(Request::SearchNames {
            text: "a".into(),
            under: None,
            hidden: false,
            max: 200,
        })
    );
    let json = c.json();
    assert_eq!(json["items"], json!([]));
    // what the index leaves out, and the hidden entries that were not asked
    let missing = json["missing"].as_array().unwrap();
    assert_eq!(missing.len(), 1);
    let said = missing[0].as_str().unwrap();
    assert!(
        said.contains("AppData") && said.contains("hidden entries"),
        "{said}"
    );
}

fn files(truncated: bool, timed_out: bool, unread: bool) -> Reply {
    Reply::Files(FilesReply {
        items: vec![file(r"C:\x\a.txt")],
        truncated,
        timed_out,
        unread,
    })
}

#[test]
fn every_rule_of_a_search_of_files_reaches_hold() {
    let c = called(
        "search_files",
        json!({
            "path": "/mnt/c/x", "name": "*.txt", "content": "fact", "regex": true,
            "case_sensitive": true, "whole_words": true, "min_size": 1024,
            "modified_since": "1970-01-02", "subfolders": false, "archives": true,
            "hidden": true, "folders": false, "limit": 7, "timeout_s": 90,
        }),
        files(false, false, false),
    );
    let rule = Advanced {
        content: Some(ContentRule {
            text: "fact".into(),
            case: true,
            whole_words: true,
            regex: true,
        }),
        size: Some(SizeRule::Over(1023)),
        modified: Some(DateRule::Since { ms: 86_400_000 }),
        subfolders: false,
        in_archives: true,
        hidden: true,
        folders: false,
        ..Advanced::named("*.txt", Places::Folders(vec![r"C:\x".into()]))
    };
    let expected = Request::SearchFiles {
        rule,
        max: 7,
        timeout_s: 60,
    };
    assert_eq!(c.asked, Some(expected));
    let json = c.json();
    assert_eq!(json.get("missing"), None);
    assert_eq!(json["items"][0]["path"], "/mnt/c/x/a.txt");
}

#[test]
fn a_search_of_files_walks_by_default() {
    let args = json!({"path": "/mnt/c/x", "name": "a"});
    let c = called("search_files", args, files(false, false, false));
    // (without any other rule, Hold would ask its index)
    let rule = Advanced {
        modified: Some(DateRule::Since { ms: i64::MIN }),
        ..Advanced::named("a", Places::Folders(vec![r"C:\x".into()]))
    };
    let expected = Request::SearchFiles {
        rule,
        max: 200,
        timeout_s: 30,
    };
    assert_eq!(c.asked, Some(expected));
}

/// The paths alone, folders apart; sizes and dates when asked for, or when they are what is searched.
#[test]
fn a_search_of_files_gives_details_when_they_matter() {
    let found = |rest: Value| {
        let mut args = json!({"path": "/mnt/c/x"});
        let all = args.as_object_mut().unwrap();
        all.extend(rest.as_object().unwrap().clone());
        let folder = Item {
            is_dir: true,
            size: None,
            ..file(r"C:\x\b")
        };
        let reply = Reply::Files(FilesReply {
            items: vec![folder, file(r"C:\x\a.txt")],
            truncated: false,
            timed_out: false,
            unread: false,
        });
        called("search_files", args, reply).json()
    };
    let paths = json!({"folders": ["/mnt/c/x/b"], "files": ["/mnt/c/x/a.txt"]});
    assert_eq!(found(json!({"content": "fact"})), paths);
    assert_eq!(found(json!({"min_size": 1, "details": false})), paths);
    for args in [
        json!({"details": true}),
        json!({"min_size": 1}),
        json!({"max_size": 9}),
        json!({"modified_since": "1970-01-02"}),
    ] {
        let json = found(args);
        assert_eq!(json["items"][0]["type"], "folder", "{json}");
        assert_eq!(json["items"][1]["path"], "/mnt/c/x/a.txt");
        assert!(json["items"][1]["size"].is_u64(), "{json}");
    }
}

#[test]
fn files_say_what_they_miss() {
    for (reply, word) in [
        (files(true, false, false), "more results"),
        (files(false, true, false), "stopped after 30 s"),
        (files(false, false, true), "could not be read"),
    ] {
        let json = called("search_files", json!({"path": "/mnt/c"}), reply).json();
        let missing = json["missing"].as_array().unwrap();
        assert_eq!(missing.len(), 1, "{json}");
        assert!(missing[0].as_str().unwrap().contains(word), "{json}");
    }
}

#[test]
fn sizes_and_dates_are_bounds_hold_can_hold() {
    let bounds = |args: Value| {
        let mut all = json!({"path": "/mnt/c"});
        let all_args = all.as_object_mut().unwrap();
        all_args.extend(args.as_object().unwrap().clone());
        let args: SearchFilesArgs = serde_json::from_value(all).unwrap();
        rule(&args).map(|r| (r.size, r.modified))
    };
    let any = Some(DateRule::Since { ms: i64::MIN });
    assert_eq!(bounds(json!({"min_size": 0})), Ok((None, any)));
    assert_eq!(
        bounds(json!({"max_size": 10})),
        Ok((Some(SizeRule::Under(11)), None))
    );
    assert_eq!(bounds(json!({"max_size": u64::MAX})), Ok((None, any)));
    let both = bounds(json!({"min_size": 1, "max_size": 2})).unwrap_err();
    assert!(both.contains("not both"), "{both}");

    for (text, ms) in [
        ("1970-01-01T01:00:00+01:00", 0),
        ("1970-01-01T00:00:01Z", 1000),
        ("1970-01-01T00:00:02", 2000),
        ("1970-01-01", 0),
    ] {
        let since = Some(DateRule::Since { ms });
        assert_eq!(
            bounds(json!({"modified_since": text})),
            Ok((None, since)),
            "{text}"
        );
    }
    let bad = bounds(json!({"modified_since": "yesterday"})).unwrap_err();
    assert!(bad.contains("ISO 8601"), "{bad}");
}

#[test]
fn show_asks_for_the_path() {
    let c = called("show", json!({"path": "/home/moi"}), Reply::Done);
    let path = r"\\wsl.localhost\Ubuntu\home\moi".into();
    assert_eq!(c.asked, Some(Request::Show { path }));
    assert!(!c.error);
}

#[test]
fn what_hold_refuses_is_a_result_marked_as_an_error() {
    let failed = Reply::Failed {
        message: r"Introuvable : C:\x".into(),
    };
    let c = called("list_folder", json!({"path": "/mnt/c/x"}), failed);
    assert!(c.error);
    assert_eq!(c.text, "Introuvable : /mnt/c/x");

    // (another path, longer than the one asked, stays whole)
    for (hold, said) in [
        (r"C:\x : accès refusé", "/mnt/c/x : accès refusé"),
        (r"« C:\x », introuvable", "« /mnt/c/x », introuvable"),
        (r"Voir C:\x.", "Voir /mnt/c/x."),
        (r"C:\x\sous", r"C:\x\sous"),
        (r"C:\xylophone", r"C:\xylophone"),
        (r"C:\x y : accès refusé", r"C:\x y : accès refusé"),
        (r"C:\x. Y", r"C:\x. Y"),
        (r"C:\x.txt, C:\x", r"C:\x.txt, /mnt/c/x"),
        (r"C:\x-2 et C:\x(1)", r"C:\x-2 et C:\x(1)"),
        (r"\\?\C:\x", r"\\?\C:\x"),
    ] {
        let message = hold.to_string();
        let c = called(
            "list_folder",
            json!({"path": "/mnt/c/x"}),
            Reply::Failed { message },
        );
        assert_eq!(c.text, said);
    }

    let closed = Err("Hold is not running.".to_string());
    let c = called_by(ubuntu(), "status", json!({}), closed);
    assert!(c.error);
    assert_eq!(c.text, "Hold is not running.");
}

#[test]
fn a_folder_in_a_name_is_refused() {
    for (tool, args) in [
        ("search_names", json!({"query": "src/main.rs"})),
        (
            "search_files",
            json!({"path": "/mnt/c", "name": "src/*.rs"}),
        ),
    ] {
        let c = called(tool, args, Reply::Done);
        assert!(c.error, "{tool}");
        assert!(c.text.contains("give the folder in path"), "{}", c.text);
        assert_eq!(c.asked, None);
    }
    // Hold looks for a word with \ in the whole path
    let args = json!({"path": "/mnt/c", "name": r"src\main"});
    assert!(!called("search_files", args, files(false, false, false)).error);
}

#[test]
fn a_longer_time_is_advised_only_when_there_is_one() {
    let advice = |timeout_s: u32| {
        let args = json!({"path": "/mnt/c", "timeout_s": timeout_s});
        let json = called("search_files", args, files(false, true, false)).json();
        json["missing"][0].as_str().unwrap().to_string()
    };
    assert!(advice(59).contains("longer timeout_s"));
    for most in [60, 90] {
        let said = advice(most);
        assert!(
            said.contains("smaller folder") && !said.contains("longer"),
            "{said}"
        );
    }
}

#[test]
fn a_path_that_cannot_be_given_never_reaches_hold() {
    for (tool, args) in [
        ("list_folder", json!({"path": "a"})),
        ("search_names", json!({"query": "a", "path": "a"})),
        ("search_files", json!({"path": "a"})),
        ("show", json!({"path": "a"})),
        ("copy", json!({"sources": ["/a", "a"], "folder": "/b"})),
        ("move", json!({"sources": ["/a"], "folder": "a"})),
        ("rename", json!({"path": "a", "name": "b"})),
        ("create_folder", json!({"path": "a"})),
        ("compress", json!({"sources": ["/a"], "archive": "a.zip"})),
        ("extract", json!({"archives": ["a.zip"], "folder": "/b"})),
        ("recycle", json!({"paths": ["/a", "a"]})),
        ("delete_permanently", json!({"paths": ["a"]})),
    ] {
        let c = called(tool, args, Reply::Done);
        assert!(c.error, "{tool}");
        assert!(c.text.contains("path must be absolute"), "{}", c.text);
        assert_eq!(c.asked, None);
    }
}

#[test]
fn windows_paths_stay_for_a_windows_caller() {
    let args = json!({"path": r"C:\x"});
    let reply = files(false, false, false);
    let c = called_by(Caller::Windows, "search_files", args, Ok(reply));
    assert_eq!(c.json(), json!({"files": [r"C:\x\a.txt"]}));
}

#[test]
fn each_tool_asks_in_hold_s_paths() {
    let own = |rest: &str| format!(r"\\wsl.localhost\Ubuntu\{rest}");
    let id = OpId(7);
    for (tool, args, asked) in [
        (
            "copy",
            json!({"sources": ["/mnt/c/a", "/home/b"], "folder": "/mnt/d"}),
            Request::Copy {
                sources: vec![r"C:\a".into(), own(r"home\b")],
                folder: r"D:\".into(),
                on_conflict: OnClash::Ask,
            },
        ),
        (
            "move",
            json!({"sources": ["/mnt/c/a"], "folder": "/mnt/d", "on_conflict": "skip"}),
            Request::Move {
                sources: vec![r"C:\a".into()],
                folder: r"D:\".into(),
                on_conflict: OnClash::Skip,
            },
        ),
        (
            "rename",
            json!({"path": "/mnt/c/a", "name": "b"}),
            Request::Rename {
                path: r"C:\a".into(),
                name: "b".into(),
            },
        ),
        (
            "rename_many",
            json!({"folder": "/mnt/c/x", "renames": [{"from": "a:b", "to": "c"}]}),
            Request::RenameMany {
                folder: r"C:\x".into(),
                names: NewNames::Given(vec![Renaming {
                    from: "a\u{f03a}b".into(),
                    to: "c".into(),
                }]),
                preview: false,
            },
        ),
        (
            "create_folder",
            json!({"path": "/home/b"}),
            Request::CreateFolder {
                path: own(r"home\b"),
            },
        ),
        (
            "compress",
            json!({"sources": ["/mnt/c/a"], "archive": "/mnt/c/a.7z"}),
            Request::Compress {
                sources: vec![r"C:\a".into()],
                archive: r"C:\a.7z".into(),
            },
        ),
        (
            "extract",
            json!({"archives": ["/mnt/c/a.zip"], "folder": "/mnt/d", "on_conflict": "keep_both"}),
            Request::Extract {
                archives: vec![r"C:\a.zip".into()],
                folder: r"D:\".into(),
                on_conflict: OnClash::KeepBoth,
            },
        ),
        (
            "recycle",
            json!({"paths": ["/mnt/c/a"]}),
            Request::Recycle {
                paths: vec![r"C:\a".into()],
            },
        ),
        ("undo", json!({"operation": 7}), Request::Undo { id }),
    ] {
        let done = OperationReply {
            undoable: true,
            ..operation(AgentOpState::Done)
        };
        let started = Reply::Started { id, undoable: true };
        let (requests, json) = talked(tool, args, vec![started, Reply::Operation(done)]);
        // (it waits for the end, a moment)
        assert_eq!(requests, [asked, Request::Operation { id, wait_s: 10 }]);
        let json = json.unwrap();
        assert_eq!(json["operation"], 7);
        assert_eq!(
            (&json["state"], &json["undoable"]),
            (&json!("done"), &json!(true))
        );
        assert_eq!((json.get("meaning"), json.get("percent")), (None, None));
    }
    let c = called("cancel", json!({"operation": 7}), Reply::Done);
    assert_eq!(c.asked, Some(Request::Cancel { id }));
    assert!(!c.error);
    let c = called("show", json!({"operation": 7}), Reply::Done);
    assert_eq!(c.asked, Some(Request::ShowOperation { id }));
    for args in [json!({}), json!({"path": "/a", "operation": 7})] {
        let c = called("show", args, Reply::Done);
        assert!(c.error && c.asked.is_none());
    }
}

#[test]
fn why_it_cannot_be_undone_is_said() {
    let note = |tool: &str, args: Value| {
        let (id, undoable) = (OpId(7), false);
        let state = match tool {
            "delete_permanently" => AgentOpState::Approval,
            _ => AgentOpState::Done,
        };
        let answers = vec![
            Reply::Started { id, undoable },
            Reply::Operation(operation(state)),
        ];
        let json = talked(tool, args, answers).1.unwrap();
        if tool == "delete_permanently" {
            assert_eq!(json["state"], "waiting_for_the_person");
            assert!(json["meaning"].as_str().unwrap().contains("must allow it"));
        }
        assert_eq!(json["undoable"], false);
        json["note"].as_str().unwrap().to_string()
    };
    let copy = note("copy", json!({"sources": ["/a"], "folder": "/b"}));
    assert!(copy.contains("no recycle bin"), "{copy}");
    let delete = note("delete_permanently", json!({"paths": ["/a"]}));
    assert!(delete.contains("cannot be undone"), "{delete}");
    assert!(note("undo", json!({"operation": 1})).contains("undo cannot"));
}

fn operation(state: AgentOpState) -> OperationReply {
    OperationReply {
        id: OpId(7),
        state,
        percent: 50,
        undoable: false,
        undone: false,
        errors: Vec::new(),
        errors_total: 0,
        results: Vec::new(),
        results_total: 0,
        left_out: Box::default(),
        tested: None,
    }
}

fn not_done(name: &str, message: &str) -> Failure {
    Failure {
        name: name.into(),
        message: message.into(),
        check: None,
    }
}

#[test]
fn an_operation_says_where_it_stands() {
    let told = |op: OperationReply| {
        let args = json!({"operation": 7, "wait_s": 500});
        let c = called("operation", args, Reply::Operation(op));
        let (id, wait_s) = (OpId(7), 60);
        assert_eq!(c.asked, Some(Request::Operation { id, wait_s }));
        c.json()
    };
    for (state, word, meaning) in [
        (
            AgentOpState::Approval,
            "waiting_for_the_person",
            "must allow it",
        ),
        (
            AgentOpState::Asking,
            "waiting_for_the_person",
            "only the person",
        ),
        (AgentOpState::Refused, "refused", "said no"),
        (AgentOpState::Waiting, "queued", "disks"),
        (AgentOpState::Running, "running", "under way"),
        (AgentOpState::Cancelled, "stopped", "stays"),
    ] {
        let json = told(operation(state));
        assert_eq!(json["state"], word);
        assert!(json["meaning"].as_str().unwrap().contains(meaning));
    }
    // (nothing to say of what went well)
    assert_eq!(
        told(operation(AgentOpState::Done)),
        json!({"operation": 7, "state": "done", "undoable": false})
    );
    assert_eq!(told(operation(AgentOpState::Running))["percent"], 50);
    let undone = OperationReply {
        undone: true,
        ..operation(AgentOpState::Done)
    };
    assert!(told(undone)["meaning"].as_str().unwrap().contains("undone"));

    let whole = OperationReply {
        errors: vec![not_done("", r"« C:\x » : Accès refusé.")],
        errors_total: 1,
        ..operation(AgentOpState::Failed)
    };
    let json = told(whole);
    assert_eq!(json["state"], "failed");
    assert_eq!(
        json["errors"],
        json!([{"why": "« /mnt/c/x » : Accès refusé."}])
    );

    let partly = OperationReply {
        undoable: true,
        errors: vec![not_done(r"a.zip\sous\b", "Accès refusé."); 300],
        errors_total: 1500,
        results: vec![r"C:\x\a".into(), r"\\wsl.localhost\Ubuntu\h\a".into()],
        results_total: 2,
        ..operation(AgentOpState::Failed)
    };
    let args = json!({"operation": 7, "names": true});
    let json = called("operation", args, Reply::Operation(partly)).json();
    assert_eq!(json["made"], 2);
    assert_eq!(json["state"], "done_with_errors");
    assert_eq!(json["errors"].as_array().unwrap().len(), 200);
    assert_eq!(
        json["errors"][0],
        json!({"item": "a.zip/sous/b", "why": "Accès refusé."})
    );
    assert_eq!(json["results"], json!(["/mnt/c/x/a", "/h/a"]));
    assert_eq!(
        json["missing"],
        json!(["Only the first 200 of 1500 errors are given."])
    );
}

/// An agent that packs, then recycles the original, must see what is not in the archive.
#[test]
fn what_was_left_out_is_said() {
    let told = |state, links: u64, named: &[&str], skipped| {
        let op = OperationReply {
            left_out: Box::new(LeftOut {
                links,
                links_named: named.iter().map(|n| n.to_string()).collect(),
                skipped,
                no_streams: None,
            }),
            ..operation(state)
        };
        called("operation", json!({"operation": 7}), Reply::Operation(op)).json()
    };
    let json = told(AgentOpState::Done, 2, &[r"d\lien", "rond"], 0);
    assert_eq!(json["state"], "done_with_items_left_out");
    let meaning = json["meaning"].as_str().unwrap();
    assert!(!meaning.contains("without error"), "{meaning}");
    assert!(
        meaning.contains("left_out") && meaning.contains("original"),
        "{meaning}"
    );
    let left = json["left_out"].as_array().unwrap();
    assert_eq!(left.len(), 1);
    let links = left[0].as_str().unwrap();
    assert!(
        links.starts_with("2 links") && links.ends_with(": d/lien, rond."),
        "{links}"
    );

    let json = told(AgentOpState::Done, 30, &["un"], 1);
    let left = json["left_out"].as_array().unwrap();
    assert!(left[0].as_str().unwrap().contains("30 links"));
    assert!(left[0].as_str().unwrap().contains("the first: un"));
    assert!(left[1].as_str().unwrap().starts_with("1 item was skipped"));

    // said beside the errors too, and not when there is nothing to say
    let json = told(AgentOpState::Failed, 0, &[], 4);
    assert!(
        json["left_out"][0]
            .as_str()
            .unwrap()
            .starts_with("4 items were skipped")
    );
    assert_eq!(told(AgentOpState::Done, 0, &[], 0)["left_out"], Value::Null);

    // files copied without their extra data: Hold's own sentence
    let said = "3 fichiers copiés sans leurs données annexes";
    let op = OperationReply {
        left_out: Box::new(LeftOut {
            no_streams: Some(said.into()),
            ..LeftOut::default()
        }),
        ..operation(AgentOpState::Done)
    };
    let json = called("operation", json!({"operation": 7}), Reply::Operation(op)).json();
    assert_eq!(json["state"], "done_with_items_left_out");
    assert_eq!(json["left_out"], json!([said]));
}

/// Hold tidies the paths, and may name several, or a folder above.
#[test]
fn every_path_hold_refuses_is_the_agent_s() {
    let message = r"La corbeille ne prend pas « \\wsl.localhost\Ubuntu\h\a », « C:\x\b » : rien.";
    let c = called(
        "recycle",
        json!({"paths": ["/h/./a", "/mnt/c/x/y/../b"]}),
        Reply::Failed {
            message: message.into(),
        },
    );
    assert!(c.error);
    assert_eq!(
        c.text,
        "La corbeille ne prend pas « /h/a », « /mnt/c/x/b » : rien."
    );
}

#[test]
fn a_tool_takes_no_word_to_replace() {
    let args = json!({"sources": ["/a"], "folder": "/b", "on_conflict": "replace"});
    let (server, asked) = server(ubuntu(), Ok(Reply::Done));
    talk(server, "test", &[call("copy", args)]);
    assert!(asked.try_recv().is_err(), "Hold was asked");
}

/// A client that cancels a call: the link is told at once, whatever it is waiting for.
#[test]
fn a_cancelled_call_is_given_up() {
    struct Waits(Mutex<Sender<&'static str>>);
    impl Link for Waits {
        fn call(&self, _: Request, given_up: &GivenUp) -> Result<Reply, String> {
            let tell = self.0.lock().unwrap();
            tell.send("called").unwrap();
            let end = std::time::Instant::now() + LONG;
            while !given_up.is() && std::time::Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
            let said = if given_up.is() { "given up" } else { "waited" };
            tell.send(said).unwrap();
            Err(String::new())
        }
    }
    let (tell, told) = mpsc::channel();
    let link = Arc::new(Waits(Mutex::new(tell)));
    let server = Server::new(ubuntu(), link, ClientName::default());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let talk = async {
        let (ours, theirs) = tokio::io::duplex(1 << 20);
        tokio::spawn(async move {
            let running = server.serve(theirs).await.unwrap();
            running.waiting().await.unwrap();
        });
        let (reader, mut writer) = tokio::io::split(ours);
        let mut lines = BufReader::new(reader).lines();
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": 1}});
        let folder = call("create_folder", json!({"path": "/mnt/c/a"}));
        let mut send = async |message: Value| {
            let line = format!("{message}\n");
            writer.write_all(line.as_bytes()).await.unwrap();
        };
        // (the server's thread is this one: it is let run between two looks)
        let next = async || {
            loop {
                match told.try_recv() {
                    Ok(said) => return said,
                    Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
                }
            }
        };
        send(initialize("test")).await;
        lines.next_line().await.unwrap().unwrap();
        send(ready).await;
        send(folder).await;
        assert_eq!(next().await, "called");
        send(cancel).await;
        assert_eq!(next().await, "given up");
    };
    let talked = runtime.block_on(async { tokio::time::timeout(LONG, talk).await });
    talked.expect("the link was not told");
}

fn done(results: &[&str]) -> Vec<Reply> {
    let (id, undoable) = (OpId(7), true);
    let op = OperationReply {
        undoable,
        results: results.iter().map(|r| r.to_string()).collect(),
        results_total: results.len() as u32,
        ..operation(AgentOpState::Done)
    };
    vec![Reply::Started { id, undoable }, Reply::Operation(op)]
}

fn hidden(path: &str) -> Item {
    Item {
        hidden: Some(true),
        ..file(path)
    }
}

fn page(items: Vec<Item>, total: u32) -> Reply {
    Reply::Folder(FolderReply { items, total })
}

/// The sources a copy or a move sent.
fn sent(asked: &[Request]) -> &[String] {
    let sent = asked.iter().find_map(|r| match r {
        Request::Move { sources, .. } | Request::Copy { sources, .. } => Some(sources),
        _ => None,
    });
    sent.map_or(&[], Vec::as_slice)
}

#[test]
fn a_rule_takes_the_files_that_match_and_says_what_it_left() {
    let list = || {
        vec![
            folder(r"C:\x\Images"),
            folder(r"C:\x\faux.jpg"),
            file(r"C:\x\a.jpg"),
            file(r"C:\x\B.JPG"),
            file(r"C:\x\c.png"),
            file(r"C:\x\d.txt"),
            file(r"C:\x\.e.jpg"),
            hidden(r"C:\x\f.jpg"),
        ]
    };
    let args = json!({"from": "/mnt/c/x", "match": ["*.jpg", "*.png", "*.gif"], "folder": "/mnt/c/x/Images", "on_conflict": "keep_both"});
    let mut answers = vec![page(list(), 8)];
    answers.extend(done(&[
        r"C:\x\Images\a (2).jpg",
        r"C:\x\Images\B.JPG",
        r"C:\x\Images\c.png",
    ]));
    let (asked, json) = talked("move", args, answers);
    assert_eq!(
        asked,
        [
            Request::ListFolder {
                path: r"C:\x".into(),
                offset: 0,
                limit: 1000,
                sort: SortSpec::default(),
            },
            Request::Move {
                sources: [r"C:\x\a.jpg", r"C:\x\B.JPG", r"C:\x\c.png"]
                    .map(Into::into)
                    .into(),
                folder: r"C:\x\Images".into(),
                on_conflict: OnClash::KeepBoth,
            },
            Request::Operation {
                id: OpId(7),
                wait_s: 10
            },
        ]
    );
    assert_eq!(
        json.unwrap(),
        json!({
            "match": {
                "taken": 3, "other_files": 3, "other_folders": 2,
                "hidden_left": 2, "hidden_names": [".e.jpg", "f.jpg"],
                "without_match": ["*.gif"],
            },
            "operation": 7, "state": "done", "undoable": true, "made": 3,
            "new_names": ["a (2).jpg"],
        })
    );

    // with names, a folder and a hidden file among them; one that matches too is sent once
    let args = json!({"from": "/mnt/c/x", "match": ["*.png"], "names": ["faux.jpg", "f.jpg", "c.png"], "folder": "/mnt/d"});
    let mut answers = vec![page(list(), 8)];
    answers.extend(done(&[]));
    let (asked, json) = talked("copy", args, answers);
    assert_eq!(
        sent(&asked),
        [r"C:\x\faux.jpg", r"C:\x\f.jpg", r"C:\x\c.png"]
    );
    let told = &json.unwrap()["match"];
    assert_eq!(
        (&told["taken"], &told["other_folders"]),
        (&json!(3), &json!(1))
    );
}

#[test]
fn names_are_joined_to_their_folder() {
    let args = json!({"from": "/h", "names": ["a b.txt", "c:d"], "folder": "/mnt/c", "wait_s": 0});
    let (asked, json) = talked("copy", args, done(&[]));
    // (no list is asked)
    assert_eq!(asked.len(), 2);
    let own = r"\\wsl.localhost\Ubuntu\h";
    assert_eq!(
        sent(&asked),
        [format!(r"{own}\a b.txt"), format!("{own}\\c\u{f03a}d")]
    );
    assert_eq!(
        asked[1],
        Request::Operation {
            id: OpId(7),
            wait_s: 0
        }
    );
    assert_eq!(json.unwrap().get("match"), None);
}

/// Whatever is wrong with what is taken, nothing is started.
#[test]
fn a_rule_in_doubt_starts_nothing() {
    let refused = |args: Value, answers: Vec<Reply>, word: &str| {
        let mut all = json!({"folder": "/mnt/d"});
        all.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        for tool in ["copy", "move"] {
            let (asked, said) = talked(tool, all.clone(), answers.clone());
            let why = said.unwrap_err();
            assert!(why.contains(word), "{why}");
            let only_lists = asked
                .iter()
                .all(|r| matches!(r, Request::ListFolder { .. }));
            assert!(only_lists, "{asked:?}");
        }
    };
    let either = "Give either";
    refused(json!({}), vec![], either);
    refused(json!({"from": "/a"}), vec![], either);
    refused(json!({"match": ["*"]}), vec![], either);
    refused(json!({"names": ["a"], "sources": ["/b"]}), vec![], either);
    refused(json!({"from": "/a", "sources": ["/b"]}), vec![], either);
    refused(
        json!({"from": "/a", "names": ["a"], "sources": ["/b"]}),
        vec![],
        either,
    );
    refused(
        json!({"from": "a", "names": ["a"]}),
        vec![],
        "must be absolute",
    );
    refused(
        json!({"from": "/a", "names": ["../b"]}),
        vec![],
        "not paths",
    );
    for bad in ["", " *.a", "*.a;*.b", "x/*.a", r"x\", r"x\*"] {
        refused(
            json!({"from": "/a", "match": [bad]}),
            vec![],
            "one per entry",
        );
    }

    let rule = || json!({"from": "/mnt/c/x", "match": ["*.jpg"]});
    let a = || file(r"C:\x\a.jpg");
    let list = vec![page(vec![file(r"C:\x\a.txt"), hidden(r"C:\x\h.jpg")], 2)];
    refused(
        rule(),
        list,
        "1 hidden match, which only names can give: h.jpg",
    );
    // changed between two parts: shorter, or the same entry twice
    refused(
        rule(),
        vec![page(vec![a()], 2), page(vec![], 1)],
        "changed while",
    );
    refused(
        rule(),
        vec![page(vec![a()], 2), page(vec![a()], 2)],
        "changed while",
    );
    let old = Item {
        hidden: None,
        ..a()
    };
    refused(rule(), vec![page(vec![old], 1)], "too old");
    let many = (0..10_001)
        .map(|i| file(&format!(r"C:\x\{i}.jpg")))
        .collect();
    refused(rule(), vec![page(many, 10_001)], "10001 items match");
    let gone = Reply::Failed {
        message: "Dossier introuvable".into(),
    };
    refused(rule(), vec![gone], "introuvable");
}

#[test]
fn a_long_folder_is_read_whole() {
    let part = |from: u32, to: u32| {
        let items = (from..to).map(|i| file(&format!(r"C:\x\{i}.jpg")));
        page(items.collect(), 1500)
    };
    let mut answers = vec![part(0, 1000), part(999, 1500)];
    answers.extend(done(&[]));
    let args = json!({"from": "/mnt/c/x", "match": ["*"], "folder": "/mnt/d"});
    let (asked, json) = talked("copy", args, answers);
    let offsets = asked.iter().filter_map(|r| match r {
        Request::ListFolder { offset, .. } => Some(*offset),
        _ => None,
    });
    assert_eq!(offsets.collect::<Vec<_>>(), [0, 999]);
    assert_eq!(sent(&asked).len(), 1500);
    assert_eq!(json.unwrap()["match"]["taken"], 1500);

    // one gone from the first part and one come at the end: the total is the same
    let args = json!({"from": "/mnt/c/x", "match": ["*"], "folder": "/mnt/d"});
    let (asked, said) = talked("move", args, vec![part(0, 1000), part(1000, 1501)]);
    assert!(said.unwrap_err().contains("changed while"));
    assert!(sent(&asked).is_empty());
}

#[test]
fn a_start_that_is_not_over_says_so() {
    let (id, undoable) = (OpId(7), true);
    let args = || json!({"sources": ["/a"], "folder": "/b"});
    for (state, word) in [
        (AgentOpState::Asking, "waiting_for_the_person"),
        (AgentOpState::Running, "running"),
    ] {
        let answers = vec![
            Reply::Started { id, undoable },
            Reply::Operation(operation(state)),
        ];
        let json = talked("copy", args(), answers).1.unwrap();
        assert_eq!(json["state"], word);
        assert!(
            json["meaning"].is_string() && json.get("made").is_none(),
            "{json}"
        );
    }
    // cut after the start: no error, which would have it asked again
    let started = vec![Reply::Started { id, undoable }];
    let json = talked("copy", args(), started).1.unwrap();
    assert_eq!(json["operation"], 7);
    // (nor is it sent to `operation`, which knows no number of a connection before)
    let said = json["unknown"].as_str().unwrap();
    assert!(
        said.contains("Do not start it again") && said.contains("Agents panel"),
        "{said}"
    );
}

#[test]
fn what_is_made_is_named_once_by_its_folder() {
    let args = json!({"sources": ["/mnt/c/a"], "archive": "/mnt/c/x/a.zip"});
    let json = talked("compress", args, done(&[r"C:\x\a (2).zip"]))
        .1
        .unwrap();
    assert_eq!(
        (&json["folder"], &json["names"], &json["made"]),
        (&json!("/mnt/c/x/"), &json!(["a (2).zip"]), &json!(1))
    );
    let many: Vec<String> = (0..30).map(|i| format!(r"C:\x\{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let args = json!({"archives": ["/mnt/c/a.zip"], "folder": "/mnt/c/x"});
    let json = talked("extract", args, done(&many)).1.unwrap();
    assert_eq!(json["names"].as_array().unwrap().len(), 20);
    assert_eq!(json["made"], 30);
    assert_eq!(
        json["missing"],
        json!(["Only the first 20 of 30 names are given."])
    );
}

/// A folder copied onto one of its name fills it: Hold gives what went in, whose names are not new.
#[test]
fn what_fills_a_folder_already_there_is_no_new_name() {
    let args = json!({"from": "/mnt/c/a", "names": ["Photos", "b.txt"], "folder": "/mnt/c/b/"});
    let made = [
        r"C:\b\Photos\1.jpg",
        r"C:\b\Photos\2.jpg",
        r"C:\b\b (2).txt",
    ];
    let json = talked("copy", args, done(&made)).1.unwrap();
    assert_eq!(
        (&json["made"], &json["merged"], &json["new_names"]),
        (&json!(3), &json!(2), &json!(["b (2).txt"]))
    );
}

#[test]
fn a_source_spelled_otherwise_is_no_new_name() {
    let args = json!({"sources": ["/mnt/c/x/PHOTO.JPG", r"C:\x\sub\"], "folder": "/mnt/d"});
    let json = talked("copy", args, done(&[r"D:\photo.jpg", r"D:\sub"]))
        .1
        .unwrap();
    assert_eq!((&json["made"], json.get("new_names")), (&json!(2), None));
}

#[test]
fn a_name_given_is_counted_once_whatever_its_case() {
    let told = |names: Value, items: Vec<Item>| {
        let total = items.len() as u32;
        let mut answers = vec![page(items, total)];
        answers.extend(done(&[]));
        let args =
            json!({"from": "/mnt/c/x", "match": ["*.jpg"], "names": names, "folder": "/mnt/d"});
        let (asked, json) = talked("move", args, answers);
        (sent(&asked).to_vec(), json.unwrap()["match"].clone())
    };
    let (sent, json) = told(
        json!(["A.JPG", "Notes.TXT"]),
        vec![
            file(r"C:\x\a.jpg"),
            file(r"C:\x\b.jpg"),
            file(r"C:\x\notes.txt"),
        ],
    );
    assert_eq!(sent, [r"C:\x\A.JPG", r"C:\x\Notes.TXT", r"C:\x\b.jpg"]);
    assert_eq!(
        (&json["taken"], &json["other_files"]),
        (&json!(3), &json!(0))
    );
    // (two files, in WSL)
    let two = vec![file(r"C:\x\A.jpg"), file(r"C:\x\a.jpg")];
    let (sent, _) = told(json!(["A.jpg"]), two);
    assert_eq!(sent, [r"C:\x\A.jpg", r"C:\x\a.jpg"]);
}

const FROM: &str = "/mnt/c/x";

/// Hold for `organize`: `/mnt/c/x` holds `items`, the folders of `there` are there too; every
/// operation is over at once and whole, but as `ends` says of its number.
struct Sorting {
    items: Vec<Item>,
    there: Vec<&'static str>,
    ends: Vec<(u64, OperationReply)>,
    /// The requests that act.
    asked: Arc<Mutex<Vec<Request>>>,
}

impl Link for Sorting {
    fn call(&self, request: Request, _: &GivenUp) -> Result<Reply, String> {
        let mut asked = self.asked.lock().unwrap();
        match &request {
            Request::ListFolder { path, .. } if path == r"C:\x" => {
                return Ok(page(self.items.clone(), self.items.len() as u32));
            }
            Request::ListFolder { path, .. } => {
                return match self.there.contains(&path.as_str()) {
                    true => Ok(page(vec![], 0)),
                    false => Ok(Reply::Failed {
                        message: "introuvable".into(),
                    }),
                };
            }
            Request::Operation { id, .. } => {
                if let Some((_, end)) = self.ends.iter().find(|(n, _)| *n == id.0) {
                    return Ok(Reply::Operation(OperationReply {
                        id: *id,
                        ..end.clone()
                    }));
                }
                let made = match &asked[id.0 as usize - 1] {
                    Request::Move {
                        sources, folder, ..
                    } => (sources.iter())
                        .map(|s| format!(r"{folder}\{}", last_name(s)))
                        .collect(),
                    Request::CreateFolder { path } => vec![path.clone()],
                    _ => Vec::new(),
                };
                return Ok(Reply::Operation(OperationReply {
                    id: *id,
                    undoable: true,
                    results_total: made.len() as u32,
                    results: made,
                    ..operation(AgentOpState::Done)
                }));
            }
            _ => {}
        }
        asked.push(request);
        let id = OpId(asked.len() as u64);
        Ok(Reply::Started { id, undoable: true })
    }
}

fn listed() -> Vec<Item> {
    vec![
        folder(r"C:\x\Images"),
        file(r"C:\x\a.jpg"),
        file(r"C:\x\B.PNG"),
        file(r"C:\x\c.txt"),
        file(r"C:\x\d.iso"),
        hidden(r"C:\x\h.jpg"),
    ]
}

/// The acts asked of Hold, and the answer.
fn sorted(
    items: Vec<Item>,
    ends: Vec<(u64, OperationReply)>,
    groups: Value,
) -> (Vec<Request>, Result<Value, String>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let link = Sorting {
        items,
        there: vec![r"D:\là"],
        ends,
        asked: asked.clone(),
    };
    let server = Server::new(ubuntu(), Arc::new(link), ClientName::default());
    let args = json!({"from": FROM, "groups": groups, "on_conflict": "skip"});
    let answer = talk(server, "test", &[call("organize", args)]).remove(0);
    let text = answer["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    let said = match answer["result"]["isError"] == true {
        true => Err(text.to_string()),
        false => Ok(serde_json::from_str(text).unwrap()),
    };
    let asked = asked.lock().unwrap().clone();
    (asked, said)
}

fn moved(sources: &[&str], folder: &str) -> Request {
    Request::Move {
        sources: sources.iter().map(|s| s.to_string()).collect(),
        folder: folder.into(),
        on_conflict: OnClash::Skip,
    }
}

#[test]
fn a_folder_is_sorted_in_one_call() {
    let (asked, json) = sorted(
        listed(),
        vec![],
        json!([
            {"folder": "Images", "match": ["*.jpg", "*.png"]},
            {"folder": "Textes/2026", "names": ["c.txt"], "match": ["*.jpg"]},
            {"folder": "/mnt/d/là", "names": ["d.iso"]},
            {"folder": "Rien", "match": ["*.mp3"]},
        ]),
    );
    // one folder is there, one elsewhere too; one gets nothing, and is not made
    assert_eq!(
        asked,
        [
            Request::CreateFolder {
                path: r"C:\x\Textes\2026".into()
            },
            moved(&[r"C:\x\a.jpg", r"C:\x\B.PNG"], r"C:\x\Images"),
            moved(&[r"C:\x\c.txt"], r"C:\x\Textes\2026"),
            moved(&[r"C:\x\d.iso"], r"D:\là"),
        ]
    );
    assert_eq!(
        json.unwrap(),
        json!({
            "state": "done",
            "groups": [
                {"folder": "Images", "taken": 2},
                {"folder": "Textes/2026", "taken": 1},
                {"folder": "/mnt/d/là", "taken": 1},
                {"folder": "Rien", "taken": 0},
            ],
            "left_in_from": {"files": 1, "hidden_matched": 1, "hidden_names": ["h.jpg"]},
            // the folder last, once it is empty
            "undo": [4, 3, 2, 1],
        })
    );
}

/// Whatever is wrong with one group, no group is moved.
#[test]
fn a_sort_in_doubt_moves_nothing() {
    let refused = |groups: Value, word: &str| {
        let (asked, said) = sorted(listed(), vec![], groups);
        let why = said.unwrap_err();
        assert!(why.contains(word), "{why}");
        assert!(asked.is_empty(), "{asked:?}");
    };
    let good = json!({"folder": "Images", "match": ["*.jpg"]});
    refused(json!([]), "1 to 25 groups");
    refused(json!([good, {"folder": "B"}]), "neither match nor names");
    refused(
        json!([good, {"folder": "B", "names": ["zut"]}]),
        "not directly in from: zut",
    );
    refused(
        json!([{"folder": "A", "names": ["c.txt"]}, {"folder": "B", "names": ["C.TXT"]}]),
        "more than once: c.txt",
    );
    refused(
        json!([good, {"folder": "../B", "match": ["*.txt"]}]),
        "neither the name",
    );
    refused(
        json!([good, {"folder": "", "match": ["*.txt"]}]),
        "neither the name",
    );
    refused(
        json!([good, {"folder": "/mnt/c/X/", "match": ["*.txt"]}]),
        "from itself",
    );
    refused(
        json!([good, {"folder": "B", "match": ["*.a;*.b"]}]),
        "one per entry",
    );
    refused(
        json!([{"folder": "Images", "names": ["Images"]}]),
        "both to move and where",
    );
    refused(
        json!([{"folder": "B", "match": ["*.mp3"]}]),
        "no file directly in from matches",
    );
    // a file where the folder would be
    refused(
        json!([{"folder": "c.txt", "match": ["*.jpg"]}]),
        "already named \"c.txt\"",
    );

    // what a move would refuse, once other groups have moved
    for folder in ["b.zip", "/mnt/d/b.zip/x"] {
        refused(
            json!([good, {"folder": folder, "match": ["*.txt"]}]),
            "only sorts between",
        );
    }
    // (a name that Windows would write otherwise)
    for folder in ["B.", "sous /B"] {
        refused(
            json!([good, {"folder": folder, "match": ["*.txt"]}]),
            "neither the name",
        );
    }
    // a folder that would leave with what was just put in it
    refused(
        json!([{"folder": "Images/2026", "match": ["*.jpg"]}, {"folder": "B", "names": ["Images"]}]),
        "or holds it",
    );
    let many: Vec<_> = (0..26)
        .map(|i| json!({"folder": format!("{i}"), "match": ["*"]}))
        .collect();
    refused(json!(many), "1 to 25 groups");

    // a folder that cannot be made: the files stay
    let failed = OperationReply {
        errors: vec![not_done("", "Accès refusé.")],
        errors_total: 1,
        ..operation(AgentOpState::Failed)
    };
    let groups = json!([{"folder": "A", "match": ["*.jpg"]}, {"folder": "B", "match": ["*.txt"]}]);
    let (asked, said) = sorted(listed(), vec![(2, failed)], groups);
    let why = said.unwrap_err();
    assert!(
        why.contains("No file was moved") && why.contains("Accès refusé"),
        "{why}"
    );
    assert!(why.contains("undo takes [1] away"), "{why}");
    let moves = asked.iter().filter(|r| matches!(r, Request::Move { .. }));
    assert_eq!(moves.count(), 0);
}

#[test]
fn a_group_that_is_not_whole_is_told() {
    let groups = json!([
        {"folder": "Images", "match": ["*.jpg", "*.png"]},
        {"folder": "/mnt/d/là", "names": ["c.txt"]},
    ]);
    let skipped = OperationReply {
        undoable: true,
        results: vec![r"C:\x\Images\a.jpg".into()],
        results_total: 1,
        left_out: Box::new(LeftOut {
            skipped: 1,
            ..LeftOut::default()
        }),
        ..operation(AgentOpState::Done)
    };
    for (end, state) in [
        (skipped, "done_with_items_left_out"),
        (operation(AgentOpState::Asking), "waiting_for_the_person"),
        (operation(AgentOpState::Running), "running"),
    ] {
        let json = sorted(listed(), vec![(1, end)], groups.clone()).1.unwrap();
        assert_eq!(json["state"], "not_all_done: see groups");
        let group = &json["groups"][0];
        assert_eq!(
            (&group["state"], &group["operation"]),
            (&json!(state), &json!(1))
        );
        assert_eq!(
            json["groups"][1],
            json!({"folder": "/mnt/d/là", "taken": 1})
        );
    }
    // whole, but a name changed on the way
    let renamed = OperationReply {
        undoable: true,
        results: vec![r"C:\x\Images\a (2).jpg".into(), r"C:\x\Images\B.PNG".into()],
        results_total: 2,
        ..operation(AgentOpState::Done)
    };
    let json = sorted(listed(), vec![(1, renamed)], groups).1.unwrap();
    assert_eq!(json["state"], "done");
    assert_eq!(json["groups"][0]["new_names"], json!(["a (2).jpg"]));
}

#[test]
fn several_operations_are_undone_in_turn() {
    // (each asked before its undo, and again after one that ended well: `whole` is what it says)
    let undone_or_not = |ends: Vec<OperationReply>, whole: bool| {
        let answers = ends.into_iter().zip(20..).flat_map(|(end, id)| {
            let id = OpId(id);
            let well = end.state == AgentOpState::Done && end.left_out.skipped == 0;
            let after = well.then(|| {
                Reply::Operation(OperationReply {
                    undone: whole,
                    ..operation(AgentOpState::Done)
                })
            });
            let replies = [
                Reply::Operation(OperationReply {
                    undoable: true,
                    results_total: 2,
                    ..operation(AgentOpState::Done)
                }),
                Reply::Started {
                    id,
                    undoable: false,
                },
                Reply::Operation(OperationReply { id, ..end }),
            ];
            replies.into_iter().chain(after)
        });
        talked("undo", json!({"operations": [4, 3, 1]}), answers.collect())
    };
    let undone = |ends| undone_or_not(ends, true);
    let done = || OperationReply {
        results_total: 2,
        ..operation(AgentOpState::Done)
    };
    let (asked, json) = undone(vec![done(), done(), done()]);
    let undos = asked.iter().filter_map(|r| match r {
        Request::Undo { id } => Some(id.0),
        _ => None,
    });
    assert_eq!(undos.collect::<Vec<_>>(), [4, 3, 1]);
    assert_eq!(
        json.unwrap(),
        json!({"state": "done", "undone": [4, 3, 1], "items": 6})
    );

    // (the folder is not taken away before what it holds has left it)
    let (asked, json) = undone(vec![done(), operation(AgentOpState::Running)]);
    assert_eq!(asked.len(), 7);
    let json = json.unwrap();
    assert_eq!(
        (&json["state"], &json["undone"], &json["not_undone"]),
        (&json!("not_all_undone"), &json!([4]), &json!([3, 1]))
    );
    assert_eq!(json["stopped_at"]["operation"], 21);

    // an undo that ends well, of an operation that lost some before: the folder must not follow
    let (asked, json) = undone_or_not(vec![done()], false);
    let json = json.unwrap();
    assert_eq!(
        (asked.len(), &json["state"], &json["not_undone"]),
        (4, &json!("not_all_undone"), &json!([4, 3, 1]))
    );
    assert!(json["why"].as_str().unwrap().contains("not all of it"));

    // what was changed since stays: that is not a whole undo
    let mut partly = done();
    partly.left_out.skipped = 1;
    let json = undone(vec![partly]).1.unwrap();
    assert_eq!(
        (&json["state"], &json["items"]),
        (&json!("not_all_undone"), &Value::Null)
    );
    assert_eq!(json["stopped_at"]["state"], "done_with_items_left_out");
    for args in [json!({}), json!({"operation": 1, "operations": [2]})] {
        let (asked, said) = talked("undo", args, vec![]);
        assert!(said.is_err() && asked.is_empty());
    }
}

/// One that was undone since, or has nothing to undo, does not keep the others from being undone:
/// but what Hold cannot undo is never said undone.
#[test]
fn what_cannot_be_undone_is_passed_over_and_told() {
    let done = |undoable: bool, undone: bool, results_total: u32| {
        Reply::Operation(OperationReply {
            undoable,
            undone,
            results_total,
            ..operation(AgentOpState::Done)
        })
    };
    let refusal = || Reply::Failed {
        message: hold_core::messages::AGENT_OP_FINAL.into(),
    };
    let start = || Reply::Started {
        id: OpId(9),
        undoable: false,
    };
    // undone since; a permanent deletion; a recycling, that has no results but can be undone
    let args = json!({"operations": [3, 2, 1]});
    let answers = vec![
        done(true, true, 3),
        done(false, false, 0),
        refusal(),
        done(true, false, 0),
        start(),
        done(false, false, 1),
        done(true, true, 0),
    ];
    let (asked, json) = talked("undo", args, answers);
    let undos = asked.iter().filter_map(|r| match r {
        Request::Undo { id } => Some(id.0),
        _ => None,
    });
    assert_eq!(undos.collect::<Vec<_>>(), [2, 1]);
    assert_eq!(
        json.unwrap(),
        json!({
            "state": "not_all_undone",
            "undone": [3, 1],
            "items": 1,
            "passed_over": [{"operation": 2, "why": hold_core::messages::AGENT_OP_FINAL}],
        })
    );
    // past any other refusal, a folder could go with files still in it
    for message in [
        hold_core::messages::AGENT_OP_UNDOING,
        hold_core::messages::AGENT_OP_REST_LOST,
    ] {
        let args = json!({"operations": [2, 1]});
        let refusal = Reply::Failed {
            message: message.into(),
        };
        let (asked, json) = talked("undo", args, vec![done(false, false, 0), refusal]);
        let json = json.unwrap();
        assert_eq!((asked.len(), &json["not_undone"]), (2, &json!([2, 1])));
        assert_eq!(json["why"], message);
    }
    // a refusal of one that did something stops there
    let args = json!({"operations": [2, 1]});
    let json = talked("undo", args, vec![done(true, false, 0), refusal()])
        .1
        .unwrap();
    assert_eq!(
        (&json["undone"], &json["not_undone"]),
        (&json!([]), &json!([2, 1]))
    );

    // and organize does not give it
    let skipped = OperationReply {
        left_out: Box::new(LeftOut {
            skipped: 1,
            ..LeftOut::default()
        }),
        ..operation(AgentOpState::Done)
    };
    let groups = json!([{"folder": "Images", "match": ["*.jpg"]}, {"folder": "/mnt/d/là", "names": ["c.txt"]}]);
    let json = sorted(listed(), vec![(2, skipped)], groups).1.unwrap();
    assert_eq!(
        (&json["undo"], &json["state"]),
        (&json!([1]), &json!("not_all_done: see groups"))
    );
}

#[test]
fn a_folder_that_stays_is_told() {
    let made = OperationReply {
        results_total: 1,
        ..operation(AgentOpState::Done)
    };
    let groups = json!([{"folder": "Neuf", "match": ["*.jpg"]}]);
    let json = sorted(listed(), vec![(1, made)], groups).1.unwrap();
    assert_eq!(
        (&json["state"], &json["undo"], &json["folders_that_stay"]),
        (&json!("done"), &json!([2]), &json!(["Neuf"]))
    );
}

/// Hold gives the first 1000 names: a change after them must not pass for none.
#[test]
fn names_that_are_not_all_given_are_told() {
    let many = OperationReply {
        undoable: true,
        results: vec![r"C:\x\Images\a.jpg".into()],
        results_total: 2,
        ..operation(AgentOpState::Done)
    };
    let groups = json!([{"folder": "Images", "match": ["*.jpg", "*.png"]}]);
    let json = sorted(listed(), vec![(1, many)], groups).1.unwrap();
    assert!(json["groups"][0]["missing"].is_array(), "{json}");
}

#[test]
fn an_older_hold_sorts_by_names() {
    let old = || {
        let mut items = listed();
        items.iter_mut().for_each(|i| i.hidden = None);
        items
    };
    let by_name = json!([{"folder": "Images", "names": ["a.jpg"]}]);
    let (asked, json) = sorted(old(), vec![], by_name);
    assert_eq!((asked.len(), &json.unwrap()["state"]), (1, &json!("done")));
    let (asked, said) = sorted(
        old(),
        vec![],
        json!([{"folder": "Images", "match": ["*.jpg"]}]),
    );
    assert!(asked.is_empty() && said.unwrap_err().contains("too old"));
}

/// In WSL, two names can differ by their case only: Hold takes them for one.
#[test]
fn names_of_wsl_that_hold_confuses_are_refused() {
    let said = |items: Vec<Item>, groups: Value| {
        let total = items.len() as u32;
        let args = json!({"from": "/home/moi/x", "groups": groups});
        let (asked, said) = talked("organize", args, vec![page(items, total)]);
        assert_eq!(asked.len(), 1);
        said.unwrap_err()
    };
    let x = r"\\wsl.localhost\Ubuntu\home\moi\x";
    let two = vec![file(&format!(r"{x}\A.txt")), file(&format!(r"{x}\a.txt"))];
    let why = said(two, json!([{"folder": "T", "match": ["*.txt"]}]));
    assert!(why.contains("only by the case"), "{why}");
    let there = vec![
        folder(&format!(r"{x}\images")),
        file(&format!(r"{x}\a.jpg")),
    ];
    let why = said(there, json!([{"folder": "Images", "match": ["*.jpg"]}]));
    assert!(why.contains("exact name"), "{why}");
}

/// A refusal of Hold is not a cut: only a cut stops the groups after it.
#[test]
fn a_cut_is_not_a_refusal() {
    struct Cut(Mutex<u32>, bool);
    impl Link for Cut {
        fn call(&self, request: Request, _: &GivenUp) -> Result<Reply, String> {
            match request {
                Request::ListFolder { .. } => Ok(page(listed(), 6)),
                Request::Move { .. } => {
                    let mut moves = self.0.lock().unwrap();
                    *moves += 1;
                    match (*moves, self.1) {
                        (1, true) => Err("coupé".into()),
                        (1, false) => Ok(Reply::Failed {
                            message: "Accès refusé.".into(),
                        }),
                        (n, _) => Ok(Reply::Started {
                            id: OpId(n.into()),
                            undoable: true,
                        }),
                    }
                }
                _ => Ok(Reply::Operation(OperationReply {
                    undoable: true,
                    results: vec![r"D:\là\c.txt".into()],
                    results_total: 1,
                    ..operation(AgentOpState::Done)
                })),
            }
        }
    }
    for cut in [true, false] {
        let link = Arc::new(Cut(Mutex::new(0), cut));
        let server = Server::new(ubuntu(), link.clone(), ClientName::default());
        let args = json!({"from": FROM, "groups": [
            {"folder": "Images", "match": ["*.jpg"]},
            {"folder": "/mnt/d/là", "names": ["c.txt"]},
        ]});
        let answer = talk(server, "test", &[call("organize", args)]).remove(0);
        let text = answer["result"]["content"][0]["text"].as_str().unwrap();
        let json: Value = serde_json::from_str(text).unwrap();
        assert_eq!(json["state"], "not_all_done: see groups");
        let problem = |i: usize| json["groups"][i]["problem"].as_str().unwrap_or_default();
        if cut {
            assert!(problem(0).contains("Do not start it again"), "{json}");
            assert!(problem(1).contains("Not started"), "{json}");
            assert_eq!((*link.0.lock().unwrap(), json.get("undo")), (1, None));
        } else {
            assert_eq!((problem(0), problem(1)), ("Accès refusé.", ""));
            assert_eq!(json["undo"], json!([2]));
        }
    }
}

#[test]
fn a_real_folder_of_any_name_is_taken() {
    let mut items = listed();
    items.push(folder(r"C:\x\photos.zip"));
    let groups = json!([{"folder": "photos.zip", "match": ["*.jpg"]}, {"folder": "/mnt/c/x/../y", "names": ["c.txt"]}]);
    let (asked, json) = sorted(items, vec![], groups);
    assert_eq!(json.unwrap()["state"], "done");
    assert_eq!(asked[1], moved(&[r"C:\x\a.jpg"], r"C:\x\photos.zip"));
    assert_eq!(asked[2], moved(&[r"C:\x\c.txt"], r"C:\y"));

    // from Windows, however it is written; a name that Windows would write otherwise, even there
    for bad in ["C:/b.zip/x", r"C:\x\B."] {
        let asked: Arc<Mutex<Vec<Request>>> = Arc::default();
        let mut items = listed();
        items.push(folder(r"C:\x\B."));
        let link = Sorting {
            items,
            there: vec![],
            ends: vec![],
            asked: asked.clone(),
        };
        let server = Server::new(Caller::Windows, Arc::new(link), ClientName::default());
        let args = json!({"from": "C:/x", "groups": [{"folder": bad, "match": ["*.jpg"]}]});
        let answer = talk(server, "test", &[call("organize", args)]).remove(0);
        assert_eq!(answer["result"]["isError"], true, "{answer}");
        assert!(asked.lock().unwrap().is_empty());
    }
}

#[test]
fn a_rule_renames_the_files_that_match() {
    let list = vec![
        file(r"C:\x\a.txt"),
        file(r"C:\x\b.jpg"),
        hidden(r"C:\x\c.jpg"),
    ];
    let args =
        json!({"folder": "/mnt/c/x", "match": ["*.jpg"], "name": "v-[C]", "digits": 3, "start": 5});
    let mut answers = vec![page(list, 3)];
    answers.extend(done(&[r"C:\x\v-005.jpg"]));
    let (asked, json) = talked("rename_many", args, answers);
    let mask = RenameMask {
        name: "v-[C]".into(),
        digits: 3,
        start: 5,
        ..RenameMask::default()
    };
    let names = vec!["b.jpg".into()];
    let rule = Request::RenameMany {
        folder: r"C:\x".into(),
        names: NewNames::Rule { names, mask },
        preview: false,
    };
    assert_eq!(asked[1], rule);
    let json = json.unwrap();
    assert_eq!(json["match"]["taken"], 1);
    assert_eq!(json["match"]["hidden_left"], 1);
    assert_eq!(json["names"], json!(["v-005.jpg"]));
}

#[test]
fn every_part_of_a_rule_reaches_hold() {
    let args = json!({"folder": "/mnt/c/x", "names": ["B", "a"], "name": "[N]", "ext": "txt",
        "find": "(x)", "with": "$1y", "regex": true, "case_sensitive": true, "casing": "first",
        "start": 10, "step": -2, "digits": 4});
    let (asked, _) = talked("rename_many", args, done(&[]));
    let mask = RenameMask {
        name: "[N]".into(),
        ext: "txt".into(),
        find: "(x)".into(),
        replace: "$1y".into(),
        regex: true,
        case_sensitive: true,
        casing: Casing::First,
        start: 10,
        step: -2,
        digits: 4,
    };
    let names = vec!["B".into(), "a".into()];
    let names = NewNames::Rule { names, mask };
    let (folder, preview) = (r"C:\x".into(), false);
    let whole = Request::RenameMany {
        folder,
        names,
        preview,
    };
    assert_eq!(asked[0], whole);
}

#[test]
fn pairs_and_a_rule_do_not_mix() {
    let pair = json!([{"from": "a", "to": "b"}]);
    for args in [
        json!({"folder": "/mnt/c/x"}),
        json!({"folder": "/mnt/c/x", "renames": pair, "match": ["*"]}),
        json!({"folder": "/mnt/c/x", "renames": pair, "names": ["a"]}),
        json!({"folder": "/mnt/c/x", "renames": pair, "find": "a"}),
        json!({"folder": "/mnt/c/x", "name": "[C]"}),
        // no rule, or a part that does nothing
        json!({"folder": "/mnt/c/x", "names": ["a"]}),
        json!({"folder": "/mnt/c/x", "names": ["a"], "name": "[N]", "with": "b"}),
        json!({"folder": "/mnt/c/x", "renames": [{"from": "d/a", "to": "b"}]}),
    ] {
        let (asked, said) = talked("rename_many", args.clone(), done(&[]));
        assert!(asked.is_empty() && said.is_err(), "{args}: {said:?}");
    }
}

#[test]
fn a_preview_gives_the_refusals_first() {
    let mut lines: Vec<NewName> = (0..250)
        .map(|i| NewName {
            from: format!("{i}"),
            to: format!("n{i}"),
            refusal: None,
        })
        .collect();
    lines[0].to = "0".into();
    lines[249].refusal = Some("Ce nom existe déjà dans le dossier.".into());
    let args = json!({"folder": "/mnt/c/x", "names": ["a"], "name": "[C]", "preview": true});
    let (asked, json) = talked("rename_many", args, vec![Reply::NewNames { lines }]);
    assert!(matches!(
        asked[..],
        [Request::RenameMany { preview: true, .. }]
    ));
    let json = json.unwrap();
    let names = json["names"].as_array().unwrap();
    assert_eq!(names.len(), 200);
    let first = json!({"from": "249", "to": "n249", "why": "Ce nom existe déjà dans le dossier."});
    assert_eq!(names[0], first);
    assert_eq!(names[1], json!({"from": "1", "to": "n1"}));
    assert_eq!(
        (&json["changed"], &json["unchanged"], &json["refused"]),
        (&json!(248), &json!(1), &json!(1))
    );
    let note = json["note"].as_str().unwrap();
    assert!(note.contains("Nothing was renamed"), "{note}");
    assert!(json["missing"].to_string().contains("200 of the 249"));
}

fn measured(whole: bool, timed_out: bool) -> Reply {
    let item = |path: &str, is_dir, size, files, whole| SizedItem {
        path: path.into(),
        is_dir,
        size,
        files,
        whole,
    };
    Reply::Sizes(SizesReply {
        total: 12,
        files: 3,
        items: vec![
            item(r"C:\x\gros", true, 10, 2, whole),
            item(r"C:\x\a.txt", false, 2, 1, true),
        ],
        items_total: 2,
        timed_out,
        unreadable: 0,
        online_only: 0,
    })
}

#[test]
fn sizes_are_given_in_the_agent_s_paths() {
    let args = json!({"path": "/mnt/c/x"});
    let c = called("folder_sizes", args, measured(true, false));
    let asked = Request::FolderSizes {
        path: r"C:\x".into(),
        depth: 1,
        max: 20,
        timeout_s: 30,
    };
    assert_eq!(c.asked, Some(asked));
    assert_eq!(
        c.json(),
        json!({"total_bytes": 12, "files": 3, "items": [
            {"path": "/mnt/c/x/gros", "type": "folder", "bytes": 10, "files": 2},
            {"path": "/mnt/c/x/a.txt", "type": "file", "bytes": 2},
        ]})
    );
}

#[test]
fn a_measure_cut_short_says_so() {
    let said = |timeout_s: u32, reply: Reply| {
        let args = json!({"path": "/mnt/c/x", "timeout_s": timeout_s});
        called("folder_sizes", args, reply).json()
    };
    let json = said(30, measured(false, true));
    assert_eq!(json["items"][0]["partial"], true);
    let missing = json["missing"].to_string();
    assert!(missing.contains("after 30 s") && missing.contains("longer timeout_s"));
    let missing = said(60, measured(false, true))["missing"].to_string();
    assert!(missing.contains("after 60 s") && !missing.contains("longer timeout_s"));

    let Reply::Sizes(sizes) = measured(true, false) else {
        unreachable!()
    };
    let less = SizesReply {
        items_total: 9,
        unreadable: 2,
        online_only: 1,
        ..sizes
    };
    let json = said(30, Reply::Sizes(less));
    let missing = json["missing"].as_array().unwrap();
    assert_eq!(missing.len(), 3, "{missing:?}");
    let missing = json["missing"].to_string();
    for word in ["2 of the 9", "2 folders", "1 file"] {
        assert!(missing.contains(word), "{word}: {missing}");
    }
}

#[test]
fn a_text_to_find_is_as_hold_has_it() {
    let find = |caller: Caller, regex: bool| {
        let args =
            json!({"folder": r"C:\x", "names": ["a"], "find": "1:2?", "with": "-", "regex": regex});
        let args = match caller {
            Caller::Windows => args,
            _ => {
                let mut args = args;
                args["folder"] = json!("/mnt/c/x");
                args
            }
        };
        match called_by(caller, "rename_many", args, Ok(Reply::Done)).asked {
            Some(Request::RenameMany {
                names: NewNames::Rule { mask, .. },
                ..
            }) => mask.find,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(find(ubuntu(), false), "1\u{f03a}2\u{f03f}");
    assert_eq!(find(ubuntu(), true), "1:2?");
    assert_eq!(find(Caller::Windows, false), "1:2?");
}

fn difference(path: &str, is_dir: bool, kind: DiffKind) -> Difference {
    Difference {
        path: path.into(),
        is_dir,
        kind,
    }
}

fn compared() -> ComparedReply {
    ComparedReply {
        id: 3,
        running: false,
        seen: 20,
        equal: 8,
        counts: vec![(DiffKind::OnlyLeft, 2), (DiffKind::NewerRight, 1)],
        items: vec![
            difference("sous\\a\u{f03a}b.txt", false, DiffKind::OnlyLeft),
            difference("album", true, DiffKind::OnlyLeft),
            difference("c.txt", false, DiffKind::NewerRight),
        ],
        items_total: 3,
        online_only: 0,
        too_deep: 0,
        read: 0,
        links: 0,
        contents: true,
    }
}

#[test]
fn folders_are_compared_in_the_agent_s_paths() {
    let args = json!({"left": "/mnt/c/a", "right": "/mnt/d/a", "contents": true});
    let c = called("compare_folders", args, Reply::Compared(compared()));
    let asked = Request::Compare {
        left: r"C:\a".into(),
        right: r"D:\a".into(),
        subfolders: true,
        contents: true,
        ignore_date: false,
        max: 200,
        wait_s: 30,
    };
    assert_eq!(c.asked, Some(asked));
    assert_eq!(
        c.json(),
        json!({
            "state": "done",
            "equal_files": 8,
            "counts": {"only_left": 2, "newer_right": 1},
            "differences": {
                "only_left": ["sous/a:b.txt", "album/"],
                "newer_right": ["c.txt"],
            },
        })
    );
    // by size and date alone, the same file is only thought so
    let args = json!({"left": "/mnt/c/a", "right": "/mnt/d/a"});
    let by_date = ComparedReply {
        contents: false,
        ..compared()
    };
    let json = called("compare_folders", args, Reply::Compared(by_date)).json();
    assert!(json["missing"].to_string().contains("contents"), "{json}");
}

#[test]
fn a_comparison_that_goes_on_says_how_to_follow_it() {
    let running = ComparedReply {
        running: true,
        ..compared()
    };
    let args = json!({"left": "/mnt/c/a", "right": "/mnt/d/a", "contents": true});
    let json = called("compare_folders", args, Reply::Compared(running)).json();
    assert_eq!(
        (&json["state"], &json["search"], &json["next_offset"]),
        (&json!("running"), &json!(3), &json!(3))
    );
    let meaning = json["meaning"].as_str().unwrap();
    assert!(meaning.contains("not all") && meaning.contains("search"));

    let args = json!({"search": 3, "offset": 3, "limit": 10, "wait_s": 60});
    let c = called("compare_folders", args, Reply::Compared(compared()));
    let asked = Request::Lookup {
        id: 3,
        about: LookupKind::Compare,
        offset: 3,
        max: 10,
        wait_s: 60,
    };
    assert_eq!(c.asked, Some(asked));
    let c = called(
        "compare_folders",
        json!({"search": 3, "stop": true}),
        Reply::Done,
    );
    let (id, about) = (3, LookupKind::Compare);
    assert_eq!(c.asked, Some(Request::StopLookup { id, about }));
    assert!(!c.error, "{}", c.text);
}

#[test]
fn what_a_comparison_lacks_is_said() {
    let part = ComparedReply {
        items_total: 10_000,
        counts: vec![(DiffKind::OnlyLeft, 12_000)],
        online_only: 2,
        links: 1,
        too_deep: 3,
        ..compared()
    };
    let args = json!({"left": "/mnt/c/a", "right": "/mnt/d/a", "contents": true});
    let json = called("compare_folders", args, Reply::Compared(part)).json();
    // (more to ask for, though it is over)
    assert_eq!(
        (&json["search"], &json["next_offset"]),
        (&json!(3), &json!(3))
    );
    let missing = json["missing"].as_array().unwrap();
    assert_eq!(missing.len(), 4, "{missing:?}");
    let missing = json["missing"].to_string();
    for word in ["3 folders", "10000", "12000", "2 files", "1 link"] {
        assert!(missing.contains(word), "{word}: {missing}");
    }
}

#[test]
fn a_lookup_is_started_or_followed_not_both() {
    let both = "compare_folders";
    for (tool, args) in [
        (both, json!({})),
        (both, json!({"left": "/mnt/c/a"})),
        (
            both,
            json!({"left": "/mnt/c/a", "right": "/mnt/d/a", "search": 1}),
        ),
        (
            both,
            json!({"left": "/mnt/c/a", "right": "/mnt/d/a", "stop": true}),
        ),
        (
            both,
            json!({"left": "/mnt/c/a", "right": "/mnt/d/a", "offset": 5}),
        ),
        ("find_duplicates", json!({})),
        ("find_duplicates", json!({"path": "/mnt/c/a", "search": 1})),
        ("find_duplicates", json!({"path": "/mnt/c/a", "stop": true})),
    ] {
        let c = called(tool, args.clone(), Reply::Done);
        assert!(c.error && c.asked.is_none(), "{tool} {args}: {}", c.text);
    }
}

fn duplicates() -> DuplicatesReply {
    let copy = |path: &str, protected, links| DuplicateCopy {
        path: path.into(),
        modified_ms: 1_766_570_400_500,
        links,
        protected,
    };
    DuplicatesReply {
        id: 4,
        running: false,
        files: 100,
        read: (10, 10),
        wasted: 5,
        groups: vec![DuplicateGroup {
            size: 5,
            wasted: 5,
            copies: vec![copy(r"C:\a\x.bin", false, 0), copy(r"C:\w\x.bin", true, 1)],
            copies_total: 2,
        }],
        groups_total: 1,
        groups_found: 1,
        skipped: 0,
        unreadable: 0,
        online_only: 0,
    }
}

#[test]
fn duplicates_are_given_by_groups() {
    let args = json!({"path": "/mnt/c/a"});
    let c = called("find_duplicates", args, Reply::Duplicates(duplicates()));
    let asked = Request::Duplicates {
        path: r"C:\a".into(),
        min: 1024 * 1024,
        max: 50,
        wait_s: 30,
    };
    assert_eq!(c.asked, Some(asked));
    let json = c.json();
    assert_eq!(json["state"], "done");
    assert_eq!(json["bytes_to_free"], 5);
    let modified = "2025-12-24T10:00:00Z";
    assert_eq!(
        json["groups"],
        json!([{
            "bytes_each": 5,
            "bytes_to_free": 5,
            "copies": [
                {"path": "/mnt/c/a/x.bin", "modified": modified},
                {"path": "/mnt/c/w/x.bin", "modified": modified, "leave": "It belongs to Windows or to a program.", "other_names": 1},
            ],
        }])
    );
    assert_eq!((json.get("search"), json.get("missing")), (None, None));
}

#[test]
fn duplicates_say_where_they_are_and_what_they_miss() {
    let walking = DuplicatesReply {
        running: true,
        groups: Vec::new(),
        groups_total: 0,
        read: (0, 0),
        ..duplicates()
    };
    let args = || json!({"path": "/mnt/c/a", "min_size": 1});
    let json = called(
        "find_duplicates",
        args(),
        Reply::Duplicates(walking.clone()),
    )
    .json();
    assert_eq!(
        (&json["state"], &json["search"]),
        (&json!("running"), &json!(4))
    );
    assert!(json["meaning"].as_str().unwrap().contains("100 files"));
    assert_eq!(
        (json.get("groups"), json.get("bytes_to_free")),
        (None, None)
    );
    let reading = DuplicatesReply {
        read: (25, 100),
        ..walking
    };
    let json = called("find_duplicates", args(), Reply::Duplicates(reading)).json();
    assert!(
        json["meaning"]
            .as_str()
            .unwrap()
            .contains("25 of 100 bytes")
    );

    let mut part = duplicates();
    part.groups[0].copies_total = 30;
    let part = DuplicatesReply {
        groups_total: 60,
        groups_found: 70,
        skipped: 1,
        unreadable: 2,
        online_only: 3,
        ..part
    };
    let json = called("find_duplicates", args(), Reply::Duplicates(part)).json();
    assert_eq!(
        (&json["search"], &json["next_offset"]),
        (&json!(4), &json!(1))
    );
    assert_eq!(json["groups"][0]["copies_total"], 30);
    let missing = json["missing"].to_string();
    for word in ["60 of the 70", "1 file could", "2 folders", "3 files are"] {
        assert!(missing.contains(word), "{word}: {missing}");
    }
}

#[test]
fn a_test_says_what_it_proves() {
    let tested = |tested: Tested, state| {
        let op = OperationReply {
            tested: Some(tested),
            errors: match state {
                AgentOpState::Failed => vec![not_done("a.txt", "Abîmé.")],
                _ => Vec::new(),
            },
            errors_total: u32::from(state == AgentOpState::Failed),
            ..operation(state)
        };
        let started = Reply::Started {
            id: OpId(7),
            undoable: false,
        };
        let args = json!({"archive": "/mnt/c/a.zip"});
        let (asked, json) = talked("test_archive", args, vec![started, Reply::Operation(op)]);
        let archive = r"C:\a.zip".into();
        assert_eq!(asked[0], Request::TestArchive { archive });
        json.unwrap()
    };
    let good = Tested {
        files: 12,
        unverified: false,
        open_ended: false,
        unread: 0,
    };
    let json = tested(good, AgentOpState::Done);
    assert_eq!(
        (&json["state"], &json["files_read"]),
        (&json!("done"), &json!(12))
    );
    assert_eq!((json.get("left_out"), json.get("made")), (None, None));
    assert!(json["note"].as_str().unwrap().contains("nothing to undo"));
    for (doubt, word) in [
        (Tested { files: 0, ..good }, "no file"),
        (Tested { unread: 2, ..good }, "2 of its items"),
        (
            Tested {
                unverified: true,
                ..good
            },
            "checksum",
        ),
        (
            Tested {
                open_ended: true,
                ..good
            },
            "where it ends",
        ),
    ] {
        let json = tested(doubt, AgentOpState::Done);
        assert_eq!(json["state"], "done_without_proof", "{word}");
        assert!(json["left_out"].to_string().contains(word), "{json}");
    }
    let json = tested(good, AgentOpState::Failed);
    assert_eq!(json["state"], "done_with_errors");
    assert_eq!(json["errors"][0]["item"], "a.txt");
    assert!(json["meaning"].as_str().unwrap().contains("not found good"));
    // stopped: what it had read proves nothing
    let json = tested(good, AgentOpState::Cancelled);
    assert_eq!(json["state"], "stopped");
    assert!(json["meaning"].as_str().unwrap().contains("not to its end"));
}

fn red(path: &str, gone: bool) -> TaggedItem {
    TaggedItem {
        path: path.into(),
        tags: vec![TagColor::Red, TagColor::Blue],
        gone,
    }
}

#[test]
fn tags_are_read_with_the_person_s_names() {
    let reply = Reply::Tags {
        names: vec![
            (TagColor::Red, "À relire".into()),
            (TagColor::Blue, "Bleu".into()),
        ],
        items: vec![red(r"C:\x\a", false), red(r"C:\x\b", true)],
        total: 5,
    };
    let args = json!({"under": "/mnt/c/x", "colors": ["red"], "offset": 1, "limit": 2});
    let c = called("tags", args, reply);
    let asked = Request::Tags {
        paths: Vec::new(),
        under: Some(r"C:\x".into()),
        colors: vec![TagColor::Red],
        offset: 1,
        max: 2,
    };
    assert_eq!(c.asked, Some(asked));
    assert_eq!(
        c.json(),
        json!({
            "colors": {"red": "À relire", "blue": "Bleu"},
            "total": 5,
            "next_offset": 3,
            "items": [
                {"path": "/mnt/c/x/a", "tags": ["red", "blue"]},
                {"path": "/mnt/c/x/b", "tags": ["red", "blue"], "gone": true},
            ],
        })
    );
}

#[test]
fn tags_are_changed_and_what_they_were_is_told() {
    let args = json!({"paths": ["/mnt/c/x/a", "/home/b"], "add": ["green"], "remove": ["red"]});
    let before = vec![red(r"C:\x\a", false)];
    let changed = 2;
    let c = called("tags", args, Reply::TagsChanged { changed, before });
    let asked = Request::ChangeTags {
        paths: vec![r"C:\x\a".into(), r"\\wsl.localhost\Ubuntu\home\b".into()],
        add: vec![TagColor::Green],
        remove: vec![TagColor::Red],
    };
    assert_eq!(c.asked, Some(asked));
    assert_eq!(
        c.json(),
        json!({
            "changed": 2,
            "before": [{"path": "/mnt/c/x/a", "tags": ["red", "blue"]}],
        })
    );
}

#[test]
fn tags_are_read_or_changed_not_both() {
    for args in [
        json!({"add": ["red"]}),
        json!({"under": "/mnt/c/x", "add": ["red"]}),
        json!({"paths": ["/mnt/c/a"], "under": "/mnt/c", "remove": ["red"]}),
        json!({"paths": ["/mnt/c/a"], "colors": ["red"], "remove": ["red"]}),
        json!({"paths": ["/mnt/c/a"], "under": "/mnt/c"}),
    ] {
        let c = called("tags", args.clone(), Reply::Done);
        assert!(c.error && c.asked.is_none(), "{args}: {}", c.text);
    }
}

#[test]
fn a_synchronisation_is_asked_to_the_person() {
    let reply = SyncReply {
        id: 3,
        asked: Some(OpId(9)),
        to_right: 5,
        bytes: 33,
        replaced: 2,
        erased: 1,
        to_bin: 1,
        aside: vec![Aside {
            path: r"sous\album".into(),
            is_dir: true,
            why: AsideWhy::Online,
        }],
        aside_total: 4,
        links: 1,
        ..SyncReply::default()
    };
    let args = json!({"left": "/mnt/c/a", "right": "/mnt/e/b", "mode": "mirror", "wait_s": 500});
    let c = called("sync_folders", args, Reply::Sync(reply.into()));
    let asked = Request::Sync {
        left: r"C:\a".into(),
        right: r"E:\b".into(),
        mode: SyncMode::Mirror,
        contents: false,
        max: 200,
        wait_s: 60,
    };
    assert_eq!(c.asked, Some(asked));
    let json = c.json();
    assert_eq!(json["state"], "asked_to_the_person");
    assert_eq!((&json["operation"], json.get("search")), (&json!(9), None));
    let plan = json!({
        "files_to_right": 5, "files_to_left": 0, "bytes": 33,
        "over_older": 2, "lost_for_good": 1, "to_recycle_bin": 1,
    });
    assert_eq!(json["plan"], plan);
    assert_eq!(json["left_alone"], json!({"only_online": ["sous/album/"]}));
    let missing = json["missing"].to_string();
    for word in ["same size and date", "first 1 of the 4", "1 link"] {
        assert!(missing.contains(word), "{missing}");
    }
}

#[test]
fn a_synchronisation_is_followed_until_it_asks() {
    let running = SyncReply {
        id: 3,
        running: true,
        seen: 40,
        ..SyncReply::default()
    };
    let c = called(
        "sync_folders",
        json!({"search": 3}),
        Reply::Sync(running.into()),
    );
    let asked = Request::Lookup {
        id: 3,
        about: LookupKind::Sync,
        offset: 0,
        max: 200,
        wait_s: 30,
    };
    assert_eq!(c.asked, Some(asked));
    let json = c.json();
    assert_eq!(
        (&json["state"], &json["search"]),
        (&json!("running"), &json!(3))
    );
    assert_eq!((json.get("operation"), json.get("plan")), (None, None));

    let nothing = Reply::Sync(Box::default());
    let args = json!({"left": "/mnt/c/a", "right": "/mnt/c/b"});
    let json = called("sync_folders", args, nothing).json();
    assert_eq!(json["state"], "nothing_to_do");
    for args in [
        json!({"left": "/mnt/c/a"}),
        json!({}),
        json!({"search": 1, "left": "/mnt/c/a"}),
    ] {
        let c = called("sync_folders", args.clone(), Reply::Done);
        assert!(c.error && c.asked.is_none(), "{args}: {}", c.text);
    }
}
