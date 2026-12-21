// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src-tauri/src/commands/allow_list.rs at fde6d58, adapted for Hold.

//! Every command registered in `main.rs` must also be in the `build.rs` allow-list and
//! granted by a capability, or Tauri refuses it at run time.

use std::collections::BTreeSet;
use std::path::Path;

fn registered() -> BTreeSet<String> {
    let main = include_str!("../main.rs");
    let start = main
        .find("generate_handler![")
        .expect("generate_handler! in main.rs");
    let body = &main[start..];
    let body = &body[..body.find(']').expect("end of generate_handler!")];
    body.split(',')
        .filter_map(|path| path.trim().rsplit("::").next())
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.contains('['))
        .map(String::from)
        .collect()
}

fn allowed() -> BTreeSet<String> {
    let build = include_str!("../../build.rs");
    let start = build
        .find(".commands(&[")
        .expect("commands list in build.rs");
    let list = &build[start..];
    let list = &list[..list.find(']').expect("end of the commands list")];
    list.split('"')
        .skip(1)
        .step_by(2)
        .map(String::from)
        .collect()
}

fn granted() -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    std::fs::read_dir(dir)
        .expect("capabilities directory")
        .map(|entry| std::fs::read_to_string(entry.expect("entry").path()).expect("capability"))
        .collect()
}

#[test]
fn every_registered_command_is_allowed_and_granted() {
    let registered = registered();
    assert!(registered.contains("rows"), "parser found {registered:?}");
    let allowed = allowed();
    let granted = granted();
    for name in &registered {
        assert!(allowed.contains(name), "{name} is missing from build.rs");
        let permission = format!("\"allow-{}\"", name.replace('_', "-"));
        assert!(
            granted.contains(&permission),
            "{name} has no {permission} in capabilities/"
        );
    }
    for name in &allowed {
        assert!(
            registered.contains(name),
            "{name} is in build.rs but not registered"
        );
    }
}
