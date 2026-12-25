//! The tools, called as an MCP client does, over a stream in memory, against a link that keeps
//! what it is asked and answers what the test says.

use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use hold_core::agents::protocol::{DriveInfo, PaneInfo};
use hold_core::ops::{Failure, LeftOut};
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
        self.answers.lock().unwrap().remove(0)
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

fn file(path: &str) -> Item {
    Item {
        path: path.into(),
        name: "unused".into(),
        is_dir: false,
        size: Some(5),
        modified_ms: Some(1_766_570_400_500),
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
            "compress",
            "copy",
            "create_folder",
            "delete_permanently",
            "extract",
            "list_folder",
            "move",
            "operation",
            "recycle",
            "rename",
            "search_files",
            "search_names",
            "show",
            "status",
            "undo",
        ]
    );
    // no agent is offered to replace
    for t in tools {
        let schema = t["inputSchema"].to_string().to_lowercase();
        assert!(!schema.contains("replace"), "{schema}");
    }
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
                {"path": "/mnt/c/x/sous", "type": "folder"},
                {"path": "/mnt/c/x/a.txt", "type": "file", "size": 5, "modified": "2025-12-24T10:00:00Z"},
            ],
        })
    );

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
        json!({"query": "facture *.pdf", "path": "/home/gch", "hidden": true, "limit": 1}),
        Reply::Names(NamesReply {
            items: vec![Item {
                size: None,
                modified_ms: None,
                ..file(r"\\wsl.localhost\Ubuntu\home\gch\a.pdf")
            }],
            truncated: true,
            not_indexed: vec![r"D:\".into()],
        }),
    );
    assert_eq!(
        c.asked,
        Some(Request::SearchNames {
            text: "facture *.pdf".into(),
            under: Some(r"\\wsl.localhost\Ubuntu\home\gch".into()),
            hidden: true,
            max: 1,
        })
    );
    let json = c.json();
    assert_eq!(json["missing"].as_array().unwrap().len(), 2, "{json}");
    assert_eq!(json["not_indexed"], json!(["/mnt/d"]));
    assert_eq!(
        json["items"],
        json!([{"path": "/home/gch/a.pdf", "type": "file"}])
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
    assert_eq!(c.json(), json!({"items": []}));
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
    let c = called("show", json!({"path": "/home/gch"}), Reply::Done);
    let path = r"\\wsl.localhost\Ubuntu\home\gch".into();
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
    let reply = Reply::Folder(FolderReply {
        items: vec![file(r"C:\x\a.txt")],
        total: 1,
    });
    let args = json!({"path": r"C:\x"});
    let c = called_by(Caller::Windows, "list_folder", args, Ok(reply));
    assert_eq!(c.json()["items"][0]["path"], r"C:\x\a.txt");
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
        let started = Reply::Started { id, undoable: true };
        let c = called(tool, args, started);
        assert_eq!(c.asked.as_ref(), Some(&asked));
        assert_eq!(c.json(), json!({"operation": 7, "undoable": true}));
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
        let json = called(tool, args, Reply::Started { id, undoable }).json();
        assert_eq!(json["undoable"], false);
        json["note"].as_str().unwrap().to_string()
    };
    let copy = note("copy", json!({"sources": ["/a"], "folder": "/b"}));
    assert!(copy.contains("no recycle bin"), "{copy}");
    let delete = note("delete_permanently", json!({"paths": ["/a"]}));
    assert!(delete.contains("waits for the person"), "{delete}");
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
        left_out: LeftOut::default(),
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
        (AgentOpState::Done, "done", "without error"),
    ] {
        let json = told(operation(state));
        assert_eq!(json["state"], word);
        assert!(json["meaning"].as_str().unwrap().contains(meaning));
    }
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
    let json = told(partly);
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
            left_out: LeftOut {
                links,
                links_named: named.iter().map(|n| n.to_string()).collect(),
                skipped,
            },
            ..operation(state)
        };
        called("operation", json!({"operation": 7}), Reply::Operation(op)).json()
    };
    let json = told(AgentOpState::Done, 2, &[r"d\lien", "rond"], 0);
    assert_eq!(json["state"], "done_with_items_left_out");
    let meaning = json["meaning"].as_str().unwrap();
    assert!(!meaning.contains("without error"), "{meaning}");
    assert!(
        meaning.contains("left_out") && meaning.contains("results"),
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
