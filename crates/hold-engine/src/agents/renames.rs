//! Many names of one folder changed for an agent, by one operation, as Ctrl M's: all of them, or
//! none. The names are computed and checked here, on one reading of the folder.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use hold_core::agents::protocol::{NewName, NewNames, Reply};
use hold_core::entry::Entry;
use hold_core::multi_rename::{self, Line, Place, Refusal, RenameItem};
use hold_core::ops::Work;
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
    let (names, rule) = match names {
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

    let from: Vec<&str> = match &names {
        Names::Given(pairs) => pairs.iter().map(|(from, _)| from.as_str()).collect(),
        Names::Ruled(names) => names.iter().map(String::as_str).collect(),
    };
    let chosen = chosen(&entries, &from, &dir)?;
    let ours: HashSet<&str> = chosen.iter().map(|e| &*e.name).collect();
    let others = entries.iter().map(|e| &*e.name);
    let others: Vec<String> = others
        .filter(|n| !ours.contains(n))
        .map(String::from)
        .collect();
    let lines = match (names, rule) {
        (Names::Given(pairs), _) => {
            let to = pairs.into_iter().map(|(_, to)| to);
            let pairs = chosen.iter().map(|e| e.name.to_string()).zip(to);
            multi_rename::given(&pairs.collect::<Vec<_>>(), &others)
        }
        (Names::Ruled(_), mask) => {
            let items = chosen.iter().map(|e| RenameItem {
                name: e.name.to_string(),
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
    if preview {
        let lines = lines.into_iter().map(|l| NewName {
            refusal: l.refusal.as_ref().map(Refusal::text),
            from: l.from,
            to: l.to,
        });
        return Ok(Reply::NewNames {
            lines: lines.collect(),
        });
    }
    if let Some(why) = refused(&lines) {
        return Err(why);
    }
    let names: Vec<(String, String)> = (lines.into_iter())
        .filter(Line::changes)
        .map(|l| (l.from, l.to))
        .collect();
    if names.is_empty() {
        return Err("Aucun nom ne change.".into());
    }
    asked.start(Work::MultiRename { dir, names }, true)
}

/// What was asked, its rule apart.
enum Names {
    Given(Vec<(String, String)>),
    Ruled(Vec<String>),
}

/// The entries of the folder `dir` that `names` give, in their order: by their exact name, else
/// without its case, as Windows finds them.
fn chosen<'a>(entries: &'a [Entry], names: &[&str], dir: &Path) -> Result<Vec<&'a Entry>, String> {
    let mut exact: HashMap<&str, usize> = HashMap::new();
    let mut loose: HashMap<String, usize> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        exact.insert(&*e.name, i);
        loose.entry(e.name.to_lowercase()).or_insert(i);
    }
    let mut seen = HashSet::new();
    let found = names.iter().map(|name| {
        let at = (exact.get(name)).or_else(|| loose.get(&name.to_lowercase()));
        let Some(&at) = at else {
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
fn refused(lines: &[Line]) -> Option<String> {
    let all = || (lines.iter()).filter_map(|l| Some((l, l.refusal.as_ref()?)));
    let mut said: Vec<String> = all()
        .take(NAMED)
        .map(|(l, why)| format!("« {} » → « {} » : {}", l.from, l.to, why.text()))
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
