//! What a rule of `copy` and `move` takes in a folder: files by the pattern of their name. It takes
//! neither folders nor hidden files, and says what it left.

use std::collections::HashSet;

use hold_core::agents::protocol::Item;
use hold_core::mask::Mask;
use serde::Serialize;

use crate::paths::{Caller, item_name};

/// The most items of a request, Hold's own limit.
pub const MOST: usize = 10_000;

/// How many hidden files are named.
const NAMED: usize = 10;

pub const TOO_OLD: &str = "This Hold is too old to tell hidden files apart, so match cannot be used with it, and nothing was started. The person can update Hold; meanwhile, give names.";

/// What a rule took, for the agent.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Told {
    /// How many items are copied or moved, those given in names included.
    taken: usize,
    /// How many files of the folder are not.
    other_files: usize,
    /// How many folders are in the folder, those given in names left out.
    other_folders: usize,
    /// The hidden files that match, not taken: how many, and the first.
    #[serde(skip_serializing_if = "is_zero")]
    hidden_left: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hidden_names: Vec<String>,
    /// The patterns no file has.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    without_match: Vec<String>,
}

pub fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Refuses a pattern that would not mean what it says: Hold's masks split at `;`, trim, and read
/// a `\` at the end as « folders ».
pub fn check(patterns: &[String]) -> Result<(), String> {
    match patterns
        .iter()
        .find(|p| p.is_empty() || p.trim() != p.as_str() || p.contains([';', '/', '\\']))
    {
        None => Ok(()),
        Some(bad) => Err(format!(
            "match takes patterns of file names, one per entry, like *.jpg: {bad:?} is not one."
        )),
    }
}

/// The names of `there` that `names` gives: without its case where nothing has it, as Windows
/// finds it; in WSL, `A` and `a` can be two files.
pub fn given<'a>(there: &'a [String], names: &[String]) -> HashSet<&'a str> {
    let exact: HashSet<&str> = there.iter().map(String::as_str).collect();
    let loose = names.iter().filter(|n| !exact.contains(n.as_str()));
    let loose: HashSet<String> = loose.map(|n| n.to_lowercase()).collect();
    let names: HashSet<&str> = names.iter().map(String::as_str).collect();
    let is_given = |n: &&String| names.contains(n.as_str()) || loose.contains(&n.to_lowercase());
    there.iter().filter(is_given).map(String::as_str).collect()
}

/// The paths of the files of `items`, a whole folder, that `patterns` take, after `named`: the
/// items already given, by their names as the agent writes them, and their paths.
///
/// # Errors
/// Says why nothing is to be started: nothing matches, too much does, or Hold does not say what is
/// hidden.
pub fn choose(
    items: &[Item],
    patterns: &[String],
    (names, named): (&[String], Vec<String>),
    caller: &Caller,
) -> Result<(Vec<String>, Told), String> {
    let masks: Vec<Mask> = patterns.iter().map(|p| Mask::parse(p)).collect();
    let mut matched = vec![false; masks.len()];
    let there: Vec<String> = (items.iter())
        .map(|item| item_name(&item.name, caller))
        .collect();
    let given = given(&there, names);
    let mut taken = named;
    let (mut other_files, mut other_folders) = (0, 0);
    let (mut hidden_left, mut hidden_names) = (0, Vec::new());
    for (item, name) in items.iter().zip(&there) {
        let hits: Vec<usize> = (0..masks.len())
            .filter(|&i| !item.is_dir && masks[i].matches(name, false))
            .collect();
        let hidden = item.hidden.ok_or(TOO_OLD)? || name.starts_with('.');
        for &i in &hits {
            matched[i] = true;
        }
        if given.contains(name.as_str()) {
            // (already in)
        } else if item.is_dir {
            other_folders += 1;
        } else if hits.is_empty() {
            other_files += 1;
        } else if hidden {
            other_files += 1;
            hidden_left += 1;
            if hidden_names.len() < NAMED {
                hidden_names.push(name.clone());
            }
        } else {
            taken.push(item.path.clone());
        }
    }
    if taken.is_empty() {
        let hidden = match hidden_left {
            0 => String::new(),
            n => format!(
                " {n} hidden match, which only names can give: {}.",
                hidden_names.join(", ")
            ),
        };
        return Err(format!(
            "No file directly in that folder matches {}: nothing was started.{hidden}",
            patterns.join(", ")
        ));
    }
    if taken.len() > MOST {
        return Err(format!(
            "{} items match, {MOST} at most per request: nothing was started. Use narrower patterns.",
            taken.len()
        ));
    }
    let without = patterns.iter().zip(&matched).filter(|(_, hit)| !**hit);
    let told = Told {
        taken: taken.len(),
        other_files,
        other_folders,
        hidden_left,
        hidden_names,
        without_match: without.map(|(p, _)| p.clone()).collect(),
    };
    Ok((taken, told))
}
