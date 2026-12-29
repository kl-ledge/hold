//! Hold's colour tags, for an agent: read, added and taken off. They are the state's; the disk is
//! only asked whether what they are about is there.

use std::path::PathBuf;

use hold_core::agents::protocol::{Reply, TaggedItem};
use hold_core::ops::check::quoted;
use hold_core::state::Core;
use hold_core::tags::{TagColor, Tagged};

use super::ops::{Asked, Found, counted, gone, whole};
use super::read::{Answer, CLOSING, MOST, absolute};

/// The most items of a request.
const ITEMS: usize = 200;

fn told(tagged: Tagged, gone: bool) -> TaggedItem {
    TaggedItem {
        path: tagged.path.to_string_lossy().into_owned(),
        tags: tagged.tags,
        gone,
    }
}

/// What is tagged among `paths`, or `under` a folder, or everywhere, with one of `colors`.
pub(super) fn tagged(
    mut asked: Asked,
    (paths, under, colors): (&[String], Option<&str>, Vec<TagColor>),
    offset: u32,
    max: u32,
) -> Answer {
    if !paths.is_empty() {
        counted(paths.len(), ITEMS)?;
    }
    let mut there = Vec::with_capacity(paths.len());
    for path in paths {
        let path = absolute(path)?;
        // (by the name the disk has, as a change does; what is gone can have tags still)
        there.push(match asked.find(&path) {
            Ok(Some(Found::OnDisk(here))) => here.source.path,
            _ => path,
        });
    }
    let paths: Vec<PathBuf> = there;
    let under = under.map(absolute).transpose()?;
    let read = |core: &Core| {
        let store = core.tags();
        let all: Vec<Tagged> = match paths.is_empty() {
            true => store.tagged(under.as_deref(), &colors).cloned().collect(),
            false => (paths.iter())
                .map(|path| Tagged {
                    path: path.clone(),
                    tags: store.tags_of(path).to_vec(),
                })
                .filter(|t| !t.tags.is_empty())
                .filter(|t| colors.is_empty() || t.tags.iter().any(|c| colors.contains(c)))
                .collect(),
        };
        let names = TagColor::ALL.map(|c| (c, store.name(c).to_string()));
        (all, names.to_vec())
    };
    let hub = &asked.session.agents.hub;
    let (all, names) = hub.read(read).ok_or(CLOSING)?;
    let total = all.len() as u32;
    let max = max.clamp(1, MOST) as usize;
    let mut items = Vec::new();
    for tagged in all.into_iter().skip(offset as usize).take(max) {
        asked.goes_on()?;
        let gone = asked.session.agents.sources.ops.look(&tagged.path).is_err();
        items.push(told(tagged, gone));
    }
    Ok(Reply::Tags {
        names,
        items,
        total,
    })
}

/// Gives `paths` the colours `add` and takes off `remove`: all of them, or none when one is not
/// there.
pub(super) fn change(
    mut asked: Asked,
    paths: &[String],
    add: Vec<TagColor>,
    remove: Vec<TagColor>,
) -> Answer {
    counted(paths.len(), ITEMS)?;
    if add.is_empty() && remove.is_empty() {
        return Err("Aucune étiquette n'est donnée.".into());
    }
    if add.iter().any(|c| remove.contains(c)) {
        return Err("La même étiquette est à mettre et à retirer.".into());
    }
    let mut items = Vec::with_capacity(paths.len());
    for path in paths {
        let path = whole(path)?;
        match asked.find(&path)?.ok_or_else(|| gone(&path))? {
            Found::OnDisk(here) => items.push(here.source.path),
            Found::Inside(..) => {
                return Err(format!(
                    "{} est dans une archive : une étiquette ne s'y met pas.",
                    quoted(&path)
                ));
            }
        }
    }
    asked.goes_on()?;
    let hub = &asked.session.agents.hub;
    let changed = move |core: &mut Core| {
        let told = core.agent_tag(&items, &add, &remove);
        (told, Default::default())
    };
    let (changed, before) = hub.intent_wait(changed).ok_or(CLOSING)?;
    Ok(Reply::TagsChanged {
        changed: changed as u32,
        before: before.into_iter().map(|t| told(t, false)).collect(),
    })
}
