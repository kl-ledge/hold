//! Many names of one folder changed for an agent, by one operation, as Ctrl M's: all of them, or
//! none. The names are computed and checked here, on one reading of the folder.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use hold_core::agents::protocol::{NewName, NewNames, Reply};
use hold_core::entry::Entry;
use hold_core::multi_rename::{self, Line, Place, Refusal, RenameItem};
use hold_core::ops::{Work, names};
use hold_core::path;

use super::ops::{Asked, MOST, NAMED, a_root, counted, is_root};
use super::read::Answer;
use crate::lister::BATCH;

/// Gives the entries of `folder` the names asked; with `preview`, only says them.
pub(super) fn rename_many(
    mut asked: Asked,
    folder: &str,
    names: NewNames,
    preview: bool,
) -> Answer {
    let (asked_names, rule) = match names {
        NewNames::Given(pairs) => {
            counted(pairs.len(), MOST)?;
            let pairs = pairs.into_iter().map(|p| (p.from, p.to));
            (Names::Given(pairs.collect()), None)
        }
        NewNames::Rule { names, mask } => {
            counted(names.len(), MOST)?;
            (Names::Ruled(names), Some(mask))
        }
    };
    let dir = asked.folder(folder)?;
    let session = asked.session;
    let mut entries: Vec<Entry> = Vec::new();
    let dirs = &session.agents.sources.dirs;
    let mut keep = |some| entries.extend(some);
    dirs.list(&dir, BATCH, &|| session.is_over(), &mut keep)
        .map_err(|e| asked.unseen(&dir, e))?;

    let from: Vec<&str> = match &asked_names {
        Names::Given(pairs) => pairs.iter().map(|(from, _)| from.as_str()).collect(),
        Names::Ruled(names) => names.iter().map(String::as_str).collect(),
    };
    // (in WSL, another case is another file)
    let any_case = !path::is_wsl(&asked.settled(&dir));
    let chosen = chosen(&entries, &from, &dir, any_case)?;
    let ours: HashSet<&str> = chosen.iter().map(|e| &*e.name).collect();
    let others = entries.iter().map(|e| &*e.name);
    let others: Vec<String> = others
        .filter(|n| !ours.contains(n))
        .map(String::from)
        .collect();
    let lines = match (asked_names, rule) {
        (Names::Given(pairs), _) => {
            let to = pairs.into_iter().map(|(_, to)| to);
            let pairs = chosen.iter().map(|e| e.name.to_string()).zip(to);
            multi_rename::given(&pairs.collect::<Vec<_>>(), &others)
        }
        (Names::Ruled(_), mask) => {
            let items = chosen.iter().map(|e| RenameItem {
                name: e.name.to_string(),
                folder: String::new(),
                is_dir: e.is_dir(),
                modified_ms: e.modified_ms,
            });
            let place = Place {
                parent: path::file_name(&dir).unwrap_or_default(),
                others: &others,
                tz: asked.env.tz.as_ref(),
            };
            let items: Vec<RenameItem> = items.collect();
            multi_rename::compute(&items, &mask.unwrap_or_default(), &place)
        }
    };
    // (the rule's fault, not a name's)
    let wrong = |l: &Line| matches!(l.refusal, Some(Refusal::BadRegex(_)));
    if let Some(why) = lines
        .iter()
        .find(|l| wrong(l))
        .and_then(|l| l.refusal.as_ref())
    {
        return Err(why.text());
    }
    let lines: Vec<NewName> = lines.into_iter().map(told).collect();
    if preview {
        return Ok(Reply::NewNames { lines });
    }
    if let Some(why) = refused(&lines) {
        return Err(why);
    }
    let names: Vec<(String, String)> = (lines.into_iter())
        .filter(|l| l.from != l.to)
        .map(|l| (l.from, l.to))
        .collect();
    if names.is_empty() {
        return Err("Aucun nom ne change.".into());
    }
    asked.start(Work::MultiRename { dir, names }, true)
}

/// The line as an agent is told it. A name Windows would misread is not changed: Hold could not
/// give it back, neither when another rename fails nor by an undo.
fn told(line: Line) -> NewName {
    let refusal = line.refusal.as_ref().map(Refusal::text);
    let misread = || match line.changes() {
        true => names::check(&line.from, false).err(),
        false => None,
    };
    let refusal = refusal.or_else(|| Some(format!("Son nom actuel : {}", misread()?.text())));
    NewName {
        from: line.from,
        to: line.to,
        refusal,
    }
}

/// What was asked, its rule apart.
enum Names {
    Given(Vec<(String, String)>),
    Ruled(Vec<String>),
}

/// The entries of the folder `dir` that `names` give, in their order: by their exact name, else,
/// with `any_case`, by the only one it can be without its case, as Windows finds them.
fn chosen<'a>(
    entries: &'a [Entry],
    names: &[&str],
    dir: &Path,
    any_case: bool,
) -> Result<Vec<&'a Entry>, String> {
    let mut exact: HashMap<&str, usize> = HashMap::new();
    let mut loose: HashMap<String, Option<usize>> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        exact.insert(&*e.name, i);
        if any_case {
            let alike = loose.entry(e.name.to_lowercase());
            alike.and_modify(|at| *at = None).or_insert(Some(i));
        }
    }
    let mut seen = HashSet::new();
    let found = names.iter().map(|name| {
        let alike = || loose.get(&name.to_lowercase()).copied().flatten();
        let Some(at) = exact.get(name).copied().or_else(alike) else {
            return Err(format!(
                "« {name} » n'est pas dans ce dossier. Rien n'est renommé."
            ));
        };
        if !seen.insert(at) {
            return Err(format!(
                "« {name} » est donné deux fois. Rien n'est renommé."
            ));
        }
        let whole = path::join(dir, &entries[at].name);
        match is_root(&whole) {
            true => Err(a_root(&whole)),
            false => Ok(&entries[at]),
        }
    });
    found.collect()
}

/// The names refused, the first [`NAMED`] with their reason, and how many more.
fn refused(lines: &[NewName]) -> Option<String> {
    let all = || (lines.iter()).filter_map(|l| Some((l, l.refusal.as_ref()?)));
    let mut said: Vec<String> = all()
        .take(NAMED)
        .map(|(l, why)| format!("« {} » → « {} » : {}", l.from, l.to, why))
        .collect();
    match all().count().saturating_sub(NAMED) {
        _ if said.is_empty() => return None,
        0 => {}
        1 => said.push("Et 1 autre nom refusé.".into()),
        n => said.push(format!("Et {n} autres noms refusés.")),
    }
    said.push("Rien n'est renommé.".into());
    Some(said.join(" "))
}
