//! The program itself, over its stdin and stdout, with a Hold that is not there (`--fake`, which
//! only a debug build has).
#![cfg(debug_assertions)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const LONG: Duration = Duration::from_secs(20);

/// The program, killed as the test ends.
struct Program {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Program {
    fn start(args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_hold-mcp"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (tell, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in stdout.lines().map_while(Result::ok) {
                let _ = tell.send(line);
            }
        });
        Program {
            stdin: child.stdin.take(),
            child,
            lines,
        }
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{message}").unwrap();
    }

    /// Asks, and gives the result. Whatever else is on stdout fails the test.
    fn ask(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let line = self.lines.recv_timeout(LONG).expect("no answer");
        let answer: Value = serde_json::from_str(&line).expect(&line);
        assert_eq!(answer["id"], id, "{line}");
        answer["result"].clone()
    }

    fn initialize(&mut self) -> Value {
        let params = json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "1"},
        });
        let answer = self.ask(1, "initialize", params);
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        answer
    }

    fn ended(&mut self) -> bool {
        let end = Instant::now() + LONG;
        while Instant::now() < end {
            if self.child.try_wait().unwrap().is_some() {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    }
}

#[test]
fn it_speaks_mcp_on_stdio() {
    let mut program = Program::start(&["--fake", "--distro", "Ubuntu"]);
    let hello = program.initialize();
    assert_eq!(hello["serverInfo"]["name"], "hold");
    assert!(hello["capabilities"]["tools"].is_object(), "{hello}");

    let listed = program.ask(2, "tools/list", json!({}));
    let mut tools: Vec<_> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    tools.sort_unstable();
    assert_eq!(
        tools,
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

    let params = json!({"name": "list_folder", "arguments": {"path": "/home/moi"}});
    let result = program.ask(3, "tools/call", params);
    assert_ne!(result["isError"], true, "{result}");
    let text = result["content"][0]["text"].as_str().unwrap();
    let folder: Value = serde_json::from_str(text).unwrap();
    assert_eq!(folder["total"], 2);
    assert_eq!(folder["folders"], json!(["sub"]));
    assert_eq!(folder["files"], json!(["a.txt"]));

    // it goes with its client
    program.stdin = None;
    assert!(program.ended(), "it runs on without a client");
    assert!(program.lines.recv_timeout(LONG).is_err(), "more on stdout");
}

#[test]
fn an_unknown_option_is_refused_off_stdout() {
    let mut program = Program::start(&["--nonsense"]);
    assert!(program.ended());
    assert!(program.lines.recv_timeout(LONG).is_err());
    assert_eq!(program.child.wait().unwrap().code(), Some(2));
}
