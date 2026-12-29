//! Gathers the release notes, `apps/hold/whats-new/<version>/notes.json`, into the one array
//! `whats_new::embedded` reads. A file that is not notes stops the build and is named.

use std::path::{Path, PathBuf};
use std::{env, fs};

use serde_json::Value;

fn main() {
    let folder =
        Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../apps/hold/whats-new");
    println!("cargo::rerun-if-changed={}", folder.display());
    let mut files: Vec<PathBuf> = fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .map(|entry| entry.unwrap().path().join("notes.json"))
        .filter(|file| file.exists())
        .collect();
    files.sort();
    let all = Value::Array(files.iter().map(|file| read(file)).collect());
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("whats_new.json");
    fs::write(out, all.to_string()).unwrap();
}

/// One notes file, checked for the fields `whats_new::Notes` asks for.
fn read(file: &Path) -> Value {
    let fail = |why: &str| -> ! { panic!("{}: {why}", file.display()) };
    let text = fs::read_to_string(file).unwrap_or_else(|e| fail(&e.to_string()));
    let notes: Value = serde_json::from_str(&text).unwrap_or_else(|e| fail(&e.to_string()));
    let feature = |f: &Value| {
        ["id", "title", "text"].iter().all(|key| f[key].is_string())
            && f["seconds"]
                .as_u64()
                .is_some_and(|s| u32::try_from(s).is_ok())
    };
    let complete = notes["version"].is_string()
        && notes["features"]
            .as_array()
            .is_some_and(|all| all.iter().all(feature));
    if !complete {
        fail("expected a version, and features with id, seconds, title and text");
    }
    if notes["features"] == Value::Array(Vec::new()) {
        fail("no feature: Hold would open « Quoi de neuf » with nothing in it");
    }
    notes
}
