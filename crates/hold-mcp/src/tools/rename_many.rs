//! `rename_many`: entries of one folder given new names by one operation, one by one or by Ctrl M's
//! rule. Hold computes and checks the names; here `match` is settled, as `copy` does.

use hold_core::agents::protocol::{NewName, NewNames, Renaming, Reply, Request};
use hold_core::multi_rename::{Casing, RenameMask};
use rmcp::RoleServer;
use rmcp::model::CallToolResult;
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::RequestContext;
use serde::{Deserialize, Serialize};

use super::pick::{self, Told};
use super::{FEW, How, MOST, Names, Server, json, result, unexpected};
use crate::paths::{Caller, child, item_name, part_of_name, to_windows};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameManyArgs {
    /// Absolute path of the folder that holds them.
    folder: String,
    /// Each name and its new one. Names can be swapped.
    #[serde(default)]
    #[schemars(length(max = 10000))]
    renames: Vec<Pair>,
    /// For a rule: patterns of the names of files directly in folder: ["*.jpg"]. Never takes
    /// folders nor hidden files.
    #[serde(default, rename = "match")]
    patterns: Vec<String>,
    /// For a rule: names of files and folders directly in folder.
    #[serde(default)]
    #[schemars(length(max = 10000))]
    names: Vec<String>,
    /// The new name without its extension: [N] the old one, [N1-3] some of its characters, [C] the
    /// counter, [P] the folder's name, [Y] [M] [D] the date modified. "trip-[C]"
    #[serde(default)]
    name: Option<String>,
    /// The new extension, without its dot; [E] the old one.
    #[serde(default)]
    ext: Option<String>,
    /// Text that becomes with, everywhere in the new name, extension included.
    #[serde(default)]
    find: Option<String>,
    /// Nothing without it: find is taken out.
    #[serde(default)]
    with: Option<String>,
    /// find is a regular expression, $1 in with its first group. It does not
    /// see the : * ? " < > | of a Linux name, which find alone does.
    #[serde(default)]
    regex: bool,
    #[serde(default)]
    case_sensitive: bool,
    #[serde(default)]
    casing: Case,
    /// The first value of [C], in the order of names, then of the names in the folder.
    #[serde(default = "one")]
    start: i64,
    #[serde(default = "one")]
    step: i64,
    /// How many digits [C] has at least.
    #[serde(default = "one_digit")]
    #[schemars(range(min = 1, max = 20))]
    digits: u8,
    /// Only give the new names: nothing is renamed.
    #[serde(default)]
    preview: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct Pair {
    from: String,
    /// The new name alone, extension included.
    to: String,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
enum Case {
    #[default]
    Same,
    Lower,
    Upper,
    First,
}

fn one() -> i64 {
    1
}

fn one_digit() -> u8 {
    1
}

/// What a preview says.
#[derive(Serialize)]
struct Preview {
    #[serde(rename = "match", skip_serializing_if = "Option::is_none")]
    matched: Option<Told>,
    changed: usize,
    unchanged: usize,
    refused: usize,
    note: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<String>,
    names: Vec<Line>,
}

#[derive(Serialize)]
struct Line {
    from: String,
    to: String,
    /// Why it is refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

impl RenameManyArgs {
    /// The rule; `None` when nothing of one is given.
    fn rule(&self, caller: &Caller) -> Option<RenameMask> {
        let given = self.name.is_some()
            || self.ext.is_some()
            || self.find.is_some()
            || self.with.is_some()
            || self.casing != Case::Same;
        let plain = RenameMask::default();
        given.then(|| RenameMask {
            name: self.name.clone().unwrap_or(plain.name),
            ext: self.ext.clone().unwrap_or(plain.ext),
            // (an expression has these characters for itself)
            find: match (&self.find, self.regex) {
                (Some(text), false) => part_of_name(text, caller),
                (find, _) => find.clone().unwrap_or_default(),
            },
            replace: self.with.clone().unwrap_or_default(),
            case_sensitive: self.case_sensitive,
            regex: self.regex,
            casing: match self.casing {
                Case::Same => Casing::Same,
                Case::Lower => Casing::Lower,
                Case::Upper => Casing::Upper,
                Case::First => Casing::First,
            },
            start: self.start,
            step: self.step,
            digits: self.digits,
        })
    }
}

impl Server {
    pub(super) async fn renamed(
        &self,
        context: &RequestContext<RoleServer>,
        args: &RenameManyArgs,
    ) -> CallToolResult {
        let (folder, names, told) = match self.new_names(context, args).await {
            Ok(new) => new,
            Err(why) => return result(Err(why)),
        };
        let preview = args.preview;
        let request = Request::RenameMany {
            folder,
            names,
            preview,
        };
        if preview {
            return result(match self.ask(context, request).await {
                Ok(Reply::NewNames { lines }) => Ok(self.preview_text(lines, told)),
                other => Err(unexpected(other)),
            });
        }
        let how = How {
            names: Names::First(FEW),
            told,
            ..How::default()
        };
        self.start(context, Ok(request), how).await
    }

    /// The folder and the names, as Hold writes them, and what `match` took.
    async fn new_names(
        &self,
        context: &RequestContext<RoleServer>,
        args: &RenameManyArgs,
    ) -> Result<(String, NewNames, Option<Told>), String> {
        let folder = to_windows(&args.folder, &self.caller)?;
        let own = |name: &String| child(&folder, name, &self.caller);
        let by_rule = !args.names.is_empty() || !args.patterns.is_empty();
        let mask = match (args.renames.is_empty(), by_rule, args.rule(&self.caller)) {
            (false, false, None) => {
                let pairs = args.renames.iter().map(|pair| {
                    Ok(Renaming {
                        from: name_of(&own(&pair.from)?),
                        to: pair.to.clone(),
                    })
                });
                let pairs = pairs.collect::<Result<_, String>>()?;
                return Ok((folder, NewNames::Given(pairs), None));
            }
            (true, true, Some(mask)) => mask,
            _ => {
                return Err("Give either renames, or a rule: names or match, with name, ext, find or casing.".into());
            }
        };
        if mask.find.is_empty() && args.with.is_some() {
            return Err("with needs find: the text it takes the place of.".into());
        }
        pick::check(&args.patterns)?;
        let named = args.names.iter().map(own);
        let named = named.collect::<Result<Vec<_>, _>>()?;
        let (paths, told) = match args.patterns.is_empty() {
            true => (named, None),
            false => {
                let items = self.whole_folder(context, &args.folder).await?;
                let named = (&args.names[..], named);
                let (paths, told) = pick::choose(&items, &args.patterns, named, &self.caller)?;
                (paths, Some(told))
            }
        };
        let names = paths.iter().map(|p| name_of(p)).collect();
        Ok((folder, NewNames::Rule { names, mask }, told))
    }

    /// The refusals first, then the names that change.
    fn preview_text(&self, lines: Vec<NewName>, matched: Option<Told>) -> String {
        let all = lines.len();
        let (bad, good): (Vec<_>, Vec<_>) = lines.into_iter().partition(|l| l.refusal.is_some());
        let refused = bad.len();
        let mut names = bad;
        names.extend(good.into_iter().filter(|l| l.from != l.to));
        let shown = names.len();
        let mut missing = Vec::new();
        if shown > MOST as usize {
            missing.push(format!("Only {MOST} of the {shown} names are given."));
        }
        let line = |l: NewName| Line {
            from: item_name(&l.from, &self.caller),
            to: item_name(&l.to, &self.caller),
            why: l.refusal,
        };
        json(&Preview {
            matched,
            changed: shown - refused,
            unchanged: all - shown,
            refused,
            note: match refused {
                0 => "Nothing was renamed: this is a preview.",
                _ => {
                    "Nothing was renamed: this is a preview. As long as one name is refused, none will be."
                }
            },
            missing,
            names: names.into_iter().take(MOST as usize).map(line).collect(),
        })
    }
}

/// The name at the end of `path`, as Hold writes both.
fn name_of(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_string()
}
