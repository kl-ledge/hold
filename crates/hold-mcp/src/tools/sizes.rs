//! `folder_sizes`: what takes room in a folder.

use hold_core::agents::protocol::SizesReply;
use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};

use super::{LONGEST, Server, json, timeout};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FolderSizesArgs {
    /// Absolute path of the folder.
    pub path: String,
    /// How many levels of entries are given, all in one list.
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = 3))]
    pub depth: u32,
    /// How many entries at most.
    #[serde(default = "twenty")]
    #[schemars(range(min = 1, max = 200))]
    pub limit: u32,
    /// Seconds after which it stops and gives what it found.
    #[serde(default = "timeout")]
    #[schemars(range(min = 1, max = 60))]
    pub timeout_s: u32,
}

fn one() -> u32 {
    1
}

fn twenty() -> u32 {
    20
}

#[derive(Serialize)]
struct Sizes {
    total_bytes: u64,
    files: u64,
    /// What the sizes lack, in words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<String>,
    items: Vec<Sized>,
}

#[derive(Serialize)]
struct Sized {
    path: String,
    #[serde(rename = "type")]
    kind: &'static str,
    bytes: u64,
    /// How many files are in a folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<u32>,
    /// Not measured to its end: it is bigger, or was not begun.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    partial: bool,
}

pub(super) fn count(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl Server {
    pub(super) fn sizes_text(&self, timeout_s: u32, sizes: SizesReply) -> String {
        let mut missing = Vec::new();
        if sizes.timed_out {
            let longer = match timeout_s < LONGEST {
                true => format!(", or give a longer timeout_s ({LONGEST} at most)"),
                false => String::new(),
            };
            missing.push(format!(
                "The measure was stopped after {timeout_s} s, before its end: total_bytes and the folders marked partial are at least that, or not begun. Measure a smaller folder{longer}."
            ));
        }
        if (sizes.items.len() as u32) < sizes.items_total {
            missing.push(format!(
                "Only the biggest {} of the {} entries are given.",
                sizes.items.len(),
                sizes.items_total
            ));
        }
        if sizes.unreadable > 0 {
            missing.push(format!(
                "{} could not be read, and counted for nothing.",
                count(sizes.unreadable.into(), "folder", "folders")
            ));
        }
        if sizes.online_only > 0 {
            missing.push(format!(
                "{} counted, but only online: no room is taken on the disk.",
                count(sizes.online_only.into(), "file is", "files are")
            ));
        }
        let items = sizes.items.into_iter().map(|item| Sized {
            path: self.path(&item.path),
            kind: if item.is_dir { "folder" } else { "file" },
            bytes: item.size,
            files: item.is_dir.then_some(item.files),
            partial: !item.whole,
        });
        json(&Sizes {
            total_bytes: sizes.total,
            files: sizes.files,
            missing,
            items: items.collect(),
        })
    }
}
