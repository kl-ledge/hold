//! `tags`: Hold's colour tags, read, added and taken off.

use std::collections::BTreeMap;

use hold_core::agents::protocol::{Reply, Request, TaggedItem};
use hold_core::tags::TagColor;
use rmcp::RoleServer;
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use serde::{Deserialize, Serialize};

use super::{MOST, Server, json, most, unexpected};
use crate::paths::to_windows;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TagsArgs {
    /// Absolute paths of the files and folders to change, or to read alone.
    #[serde(default)]
    #[schemars(length(max = 1000))]
    paths: Vec<String>,
    /// To read: only this folder and what is in it. Everywhere without paths nor under.
    #[serde(default)]
    under: Option<String>,
    /// To read: only what has one of these.
    #[serde(default)]
    colors: Vec<Color>,
    /// Put these on paths; the other tags stay.
    #[serde(default)]
    add: Vec<Color>,
    /// Take these off paths.
    #[serde(default)]
    remove: Vec<Color>,
    /// To read: next_offset of the previous result.
    #[serde(default)]
    offset: u32,
    #[serde(default = "most")]
    #[schemars(range(min = 1, max = 200))]
    limit: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
enum Color {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl From<Color> for TagColor {
    fn from(color: Color) -> Self {
        match color {
            Color::Red => TagColor::Red,
            Color::Orange => TagColor::Orange,
            Color::Yellow => TagColor::Yellow,
            Color::Green => TagColor::Green,
            Color::Blue => TagColor::Blue,
            Color::Purple => TagColor::Purple,
        }
    }
}

impl From<TagColor> for Color {
    fn from(color: TagColor) -> Self {
        match color {
            TagColor::Red => Color::Red,
            TagColor::Orange => Color::Orange,
            TagColor::Yellow => Color::Yellow,
            TagColor::Green => Color::Green,
            TagColor::Blue => Color::Blue,
            TagColor::Purple => Color::Purple,
        }
    }
}

#[derive(Serialize)]
struct Tags {
    /// What the person calls each.
    colors: BTreeMap<Color, String>,
    total: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_offset: Option<u32>,
    items: Vec<Item>,
}

#[derive(Serialize)]
struct Changed {
    changed: usize,
    /// Those of them that had no tag before.
    had_none: u32,
    /// The others, with their tags before.
    before: Vec<Item>,
}

#[derive(Serialize)]
struct Item {
    path: String,
    tags: Vec<Color>,
    /// Not on the disk any more, or out of reach.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    gone: bool,
}

impl Server {
    pub(super) async fn tagged(
        &self,
        context: &RequestContext<RoleServer>,
        args: TagsArgs,
    ) -> Result<String, String> {
        let of = |colors: Vec<Color>| colors.into_iter().map(TagColor::from).collect();
        let paths = self.windows(&args.paths)?;
        let changes = !args.add.is_empty() || !args.remove.is_empty();
        let request = if changes {
            if paths.is_empty() {
                return Err("Give paths: what to change.".into());
            }
            if args.under.is_some() || !args.colors.is_empty() || args.offset > 0 {
                return Err("add and remove go with paths alone: read first, then change.".into());
            }
            Request::ChangeTags {
                paths,
                add: of(args.add),
                remove: of(args.remove),
            }
        } else {
            if !paths.is_empty() && args.under.is_some() {
                return Err("Give either paths or under.".into());
            }
            let under = args.under.map(|under| to_windows(&under, &self.caller));
            Request::Tags {
                paths,
                under: under.transpose()?,
                colors: of(args.colors),
                offset: args.offset,
                max: args.limit.clamp(1, MOST),
            }
        };
        match self.ask(context, request).await {
            Ok(Reply::Tags {
                names,
                items,
                total,
            }) => {
                let next = args.offset.saturating_add(items.len() as u32);
                Ok(json(&Tags {
                    colors: (names.into_iter())
                        .map(|(color, name)| (color.into(), name))
                        .collect(),
                    total,
                    next_offset: (!items.is_empty() && next < total).then_some(next),
                    items: self.items(items),
                }))
            }
            Ok(Reply::TagsChanged { before, had_none }) => Ok(json(&Changed {
                changed: before.len() + had_none as usize,
                had_none,
                before: self.items(before),
            })),
            other => Err(unexpected(other)),
        }
    }

    fn items(&self, items: Vec<TaggedItem>) -> Vec<Item> {
        let item = |t: TaggedItem| Item {
            path: self.path(&t.path),
            tags: t.tags.into_iter().map(Color::from).collect(),
            gone: t.gone,
        };
        items.into_iter().map(item).collect()
    }
}
