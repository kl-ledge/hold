//! The intents of a page reach the hub in the order the page sent them, and nothing slow runs on
//! the window's thread. Read in the sources: a command that queues an intent is a plain `fn`
//! which does nothing else, and the page sends it through `intent` (`src/lib/intentOrder.ts`);
//! every other command is `async`.

use std::path::Path;

struct Command {
    name: String,
    plain: bool,
    body: String,
}

/// The sources of the page under `folder` that call Tauri's commands by themselves: only `ipc.ts`
/// and `intentOrder.ts` may.
fn direct_callers(folder: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).expect("a folder of the page") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            direct_callers(&path, found);
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let kept = ["ipc.ts", "intentOrder.ts", "testSetup.ts"].contains(&name.as_ref());
        let read = name.ends_with(".ts") || name.ends_with(".tsx");
        if kept || !read || name.contains(".test.") {
            continue;
        }
        if calls_by_itself(&std::fs::read_to_string(&path).expect("source")) {
            found.push(path.display().to_string());
        }
    }
}

fn calls_by_itself(source: &str) -> bool {
    source.contains("@tauri-apps/api/core") || source.contains("__TAURI")
}

/// The commands of a source file.
fn commands(source: &str) -> Vec<Command> {
    let source = source.replace("\r\n", "\n");
    let code: String = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(|line| [line, "\n"])
        .collect();
    code.split("#[tauri::command")
        .skip(1)
        .map(|rest| {
            let item = &rest[..rest.find("\n}\n").expect("end of the command")];
            let (head, after) = item.split_once("fn ").expect("a function");
            let name = after.split(['(', '<']).next().expect("its name");
            Command {
                name: name.to_string(),
                // (`#[tauri::command(async)]` leaves the window's thread as `async fn` does)
                plain: !head.contains("async"),
                body: after.split_once('{').expect("its body").1.to_string(),
            }
        })
        .collect()
}

/// What is wrong with `command`, `page` being the source of `ipc.ts`.
fn fault(command: &Command, page: &str) -> Option<String> {
    let name = &command.name;
    let queues = command.body.contains(".intent(");
    if queues != command.plain {
        return Some(if queues {
            format!("{name} queues an intent: a plain `fn`, or two may be swapped")
        } else {
            format!("{name} reads or waits: `async`, off the window's thread")
        });
    }
    // (`intent_wait`, a read of the state, whose lock may be held for long)
    let hub_calls = command.body.matches("hub(").count();
    let others = [".await", "spawn_blocking", "std::", "hold_win::", "crate::"];
    if queues
        && (hub_calls != command.body.matches("hub(&app).intent(").count()
            || others.iter().any(|o| command.body.contains(o)))
    {
        return Some(format!(
            "{name} does more than queue an intent, on the window's thread"
        ));
    }
    let sent = |by: &str| {
        page.lines().any(|line| {
            line.split_once(&format!("(\"{name}\""))
                .is_some_and(|(before, _)| before.contains(&format!("{by}<")))
        })
    };
    if queues && (sent("invoke") || !sent("intent")) {
        return Some(format!("ipc.ts must send {name} through `intent`"));
    }
    (!queues && sent("intent")).then(|| format!("ipc.ts: {name} would hold the intents after it"))
}

#[test]
fn the_intents_keep_the_page_s_order_and_nothing_else_is_on_the_window_s_thread() {
    let page = include_str!("../../../src/lib/ipc.ts");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).expect("src/commands") {
        let path = entry.expect("entry").path();
        if path.ends_with("order.rs") {
            continue;
        }
        found.extend(commands(&std::fs::read_to_string(path).expect("source")));
    }
    // (none escapes the reading above)
    let names: std::collections::BTreeSet<_> = found.iter().map(|c| c.name.clone()).collect();
    assert_eq!(names, super::allow_list::registered());
    let faults: Vec<_> = found.iter().filter_map(|c| fault(c, page)).collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn the_views_call_commands_through_ipc_alone() {
    let mut found = Vec::new();
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src");
    direct_callers(&page, &mut found);
    assert!(found.is_empty(), "a call out of the order: {found:?}");
    // (the reading sees one)
    assert!(calls_by_itself(include_str!("../../../src/lib/ipc.ts")));
}

#[test]
fn a_command_on_the_wrong_side_is_found() {
    let queued = "pub fn go(app: AppHandle) {\n    hub(&app).intent(|core| core.go());\n}\n";
    let read = "pub async fn go(app: AppHandle) -> u8 {\n    hub(&app).go()\n}\n";
    let ordered = r#"go: () => intent<void>("go"),"#;
    let direct = r#"go: () => invoke<void>("go"),"#;
    let wrong = |attribute: &str, code: &str, page: &str| {
        let all = commands(&format!("#[tauri::command{attribute}]\n{code}"));
        assert_eq!(all.len(), 1);
        fault(&all[0], page).is_some()
    };
    assert!(!wrong("", queued, ordered));
    assert!(!wrong("", read, direct));
    assert!(wrong("", queued, direct));
    assert!(wrong("", read, ordered));
    assert!(wrong("(async)", queued, ordered));
    assert!(wrong(
        "",
        &queued.replace("pub fn", "pub async fn"),
        ordered
    ));
    assert!(wrong("", &read.replace("async ", ""), direct));
    assert!(wrong(
        "",
        &queued.replace(".intent(", ".intent_wait("),
        ordered
    ));
    let both = queued.replace("    hub", "    hub(&app).snapshot();\n    hub");
    assert!(wrong("", &both, ordered));
}
