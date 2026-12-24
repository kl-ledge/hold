//! Changing keys from Paramètres › Raccourcis clavier (lot 6): what a combination would take
//! ([`try_key`]), setting it ([`set_key`]), a line back to its defaults, the scheme changed.
//!
//! The user's changes stay the settings' `keymap`, in the shape it always had: each change
//! writes, for every action whose keys it changed, an entry with all of that action's keys,
//! and takes away the entry of an action back to its scheme's keys. Entries this Hold does
//! not read, and those of actions the change does not touch, stay as written.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::catalog::{CATALOG, CatalogLine, Parametric};
use super::scheme::KeyScheme;
use super::{Action, KeyContext, TAKEN_FROM_QUICK_JUMP, effective_all, parse_keys, shown};

/// Why a combination cannot be given (the banner of `Reservee`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// Windows keeps it: the Windows key, Ctrl Alt Suppr, Alt Tab, Ctrl Échap, Alt Échap,
    /// Ctrl Maj Échap, Impr écran.
    Windows,
    /// Alt F4 stays Quitter's (ADR 0004).
    Quit,
    /// A key alone that types a character where letters go (the command line, the quick
    /// filter, the quick jump, the search field).
    Character,
    /// Not a combination Hold can read.
    Invalid,
    /// The action is not in Hold yet: its keys are shown, not changed (decision 15).
    NotYet,
    /// No such cell: two combinations per action, one for a line of keys changed as a block.
    Slot,
    /// A line changed as a block takes a modifier and a digit (`Alt 1…9`) or a letter
    /// (`Ctrl Alt lettre`).
    Parametric,
}

/// What a combination given to an action would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum KeyTry {
    /// No other action has it where this one works: it is taken at once.
    Free {
        /// The combination in the table's form (`Ctrl+Shift+C`).
        keys: String,
        /// As Hold writes it (`Ctrl Maj C`; `Ctrl 1…9` for a block).
        shown: String,
    },
    /// Other actions have it, where this one works too: the conflict banner.
    Taken {
        /// The combination in the table's form.
        keys: String,
        /// As Hold writes it.
        shown: String,
        /// Who has it (several for a block, or for a key of the list and of the line).
        by: Vec<KeyHolder>,
        /// « Échanger » is offered: one other action, which can take this one's old key.
        swap: bool,
    },
    /// It cannot be given.
    Refused {
        /// The combination as Hold writes it (`Win E`), or as it came when it does not read.
        shown: String,
        /// Why.
        reason: Refusal,
    },
}

/// An action that has a combination wanted for another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyHolder {
    /// The action.
    pub action: Action,
    /// Its line's label.
    pub label: String,
    /// The combination it has, in the table's form.
    pub keys: String,
    /// As Hold writes it.
    pub shown: String,
}

/// What to do with a combination other actions have: the banner's choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyResolve {
    /// « Prendre la touche »: the others lose it (also what a free key does).
    #[default]
    Take,
    /// « Échanger »: the other gets this action's old combination.
    Swap,
}

/// A change of keys done: the new `keymap`, and what the bottom line says.
#[derive(Debug, Clone, PartialEq)]
pub struct KeySet {
    /// The settings' `keymap` after the change.
    pub overrides: Value,
    /// The combination given, in the table's form; `None` for one taken away.
    pub keys: Option<String>,
    /// A block (`Alt 1…9`) changed.
    pub block: bool,
    /// The actions that lost a combination, with what they have left.
    pub taken: Vec<(Action, Vec<String>)>,
    /// The action the keys were swapped with.
    pub swapped: Option<Action>,
}

/// Every action a key may be given to, in the catalogue's order: each line's, its second
/// key's, the nine tabs and the 26 letters of the quick jump.
pub fn all_actions() -> Vec<Action> {
    let mut out = Vec::new();
    for line in CATALOG {
        match line.action {
            Action::TabGo(_) => out.extend((1..=9).map(Action::TabGo)),
            Action::QuickJump(_) => out.extend(('A'..='Z').map(Action::QuickJump)),
            a => out.push(a),
        }
        out.extend(line.second);
    }
    out
}

/// Each action's keys in `scheme` with `overrides` laid over it, those not done yet
/// included, in [`all_actions`]'s order.
pub fn keys_by_action(scheme: KeyScheme, overrides: &Value) -> Vec<(Action, Vec<String>)> {
    let table = effective_all(scheme, overrides).0;
    all_actions()
        .into_iter()
        .map(|a| {
            let mut keys: Vec<String> = Vec::new();
            for b in table.iter().filter(|b| b.action == a) {
                if !keys.contains(&b.keys) {
                    keys.push(b.keys.clone());
                }
            }
            (a, keys)
        })
        .collect()
}

fn defaults_by_action(scheme: KeyScheme) -> Vec<(Action, Vec<String>)> {
    keys_by_action(scheme, &Value::Null)
}

/// The combination Quitter keeps (ADR 0004): its cell is fixed, the other one is free.
pub(crate) const QUIT_KEEPS: &str = "Alt+F4";

/// Whether `action`'s cell `slot` is Quitter's that holds Alt F4.
fn holds_quit_keeps(table: &[(Action, Vec<String>)], action: Action, slot: usize) -> bool {
    action == Action::Quit
        && keys_of(table, action)
            .get(slot)
            .is_some_and(|k| k == QUIT_KEEPS)
}

fn keys_of(table: &[(Action, Vec<String>)], action: Action) -> &[String] {
    table
        .iter()
        .find(|(a, _)| *a == action)
        .map_or(&[], |(_, k)| k.as_slice())
}

fn keys_mut(table: &mut [(Action, Vec<String>)], action: Action) -> Option<&mut Vec<String>> {
    table.iter_mut().find(|(a, _)| *a == action).map(|(_, k)| k)
}

/// The catalogue's lines whose keys are not their scheme's: the user's changes (« + 2
/// changements », « 2 modifiés »).
pub fn changed_lines(scheme: KeyScheme, overrides: &Value) -> Vec<&'static CatalogLine> {
    let (now, defaults) = (
        keys_by_action(scheme, overrides),
        defaults_by_action(scheme),
    );
    CATALOG
        .iter()
        .filter(|line| {
            now.iter()
                .filter(|(a, _)| line.has(*a))
                .any(|(a, k)| k.as_slice() != keys_of(&defaults, *a))
        })
        .collect()
}

/// The Windows key's names a view may send (`KeyboardEvent.key` « Meta », « OS »…).
const WINDOWS_KEY: [&str; 4] = ["meta", "os", "win", "super"];

/// Combinations Windows keeps, in the table's form.
const WINDOWS_KEEPS: [&str; 6] = [
    "Ctrl+Alt+Delete",
    "Alt+Tab",
    "Alt+Shift+Tab",
    "Ctrl+Escape",
    "Alt+Escape",
    "Ctrl+Shift+Escape",
];

/// Whether a combination as a view sends it holds the Windows key, or is Impr écran: keys
/// [`parse_keys`] does not read, and Windows keeps.
pub fn refused_raw(raw: &str) -> bool {
    let parts: Vec<&str> = raw.split('+').collect();
    parts
        .iter()
        .any(|p| WINDOWS_KEY.contains(&p.to_ascii_lowercase().as_str()))
        || parts
            .last()
            .is_some_and(|k| k.eq_ignore_ascii_case("PrintScreen"))
}

/// Why `keys` (in the table's form) cannot be given to `action`; `None` when it can.
pub fn refused(action: Action, keys: &str) -> Option<Refusal> {
    if WINDOWS_KEEPS.contains(&keys) {
        return Some(Refusal::Windows);
    }
    if keys == QUIT_KEEPS && action != Action::Quit {
        return Some(Refusal::Quit);
    }
    let has = |m: &str| keys.split('+').any(|p| p == m) && keys != "+";
    let token = if keys == "+" || keys.ends_with("++") {
        "+"
    } else {
        keys.rsplit('+').next().unwrap_or(keys)
    };
    let character = token.chars().count() == 1 || token.starts_with("Digit");
    let types_there = action.contexts().iter().any(|c| {
        matches!(
            c,
            KeyContext::List | KeyContext::Line | KeyContext::Both | KeyContext::Search
        )
    });
    (character && !has("Ctrl") && !has("Alt") && types_there).then_some(Refusal::Character)
}

/// A combination as Hold writes it, the Windows key as « Win » (« Windows garde Win E pour
/// lui. »).
fn shown_raw(raw: &str) -> String {
    let parts: Vec<String> = raw
        .split('+')
        .map(|p| {
            if WINDOWS_KEY.contains(&p.to_ascii_lowercase().as_str()) {
                "Win".to_string()
            } else if p.eq_ignore_ascii_case("PrintScreen") {
                "Impr écran".to_string()
            } else if p.chars().count() == 1 {
                p.to_uppercase()
            } else {
                p.to_string()
            }
        })
        .collect();
    shown(&parts.join("+"))
}

/// The keys of a block for `keys` typed: each action of the block and its combination, or
/// `None` when `keys` is not a modifier and a digit 1 to 9 (a letter for the quick jump).
fn block(p: Parametric, keys: &str) -> Option<Vec<(Action, String)>> {
    let (mods, token) = match keys.rsplit_once('+') {
        Some((m, t)) => (format!("{m}+"), t),
        None => (String::new(), keys),
    };
    match p {
        Parametric::TabGo => {
            let d = token.strip_prefix("Digit")?.parse::<u8>().ok()?;
            (1..=9).contains(&d).then(|| {
                (1..=9)
                    .map(|n| (Action::TabGo(n), format!("{mods}Digit{n}")))
                    .collect()
            })
        }
        Parametric::QuickJump => {
            let mut c = token.chars();
            match (c.next(), c.next()) {
                (Some(l), None) if l.is_ascii_uppercase() => Some(
                    ('A'..='Z')
                        .filter(|c| !TAKEN_FROM_QUICK_JUMP.contains(c))
                        .map(|c| (Action::QuickJump(c), format!("{mods}{c}")))
                        .collect(),
                ),
                _ => None,
            }
        }
    }
}

/// A block as Hold writes it: `Ctrl 1…9`, `Ctrl Maj lettre`.
pub(crate) fn block_shown(p: Parametric, keys: &str) -> String {
    let full = shown(keys);
    let mods = full.rsplit_once(' ').map_or("", |(m, _)| m);
    let tail = match p {
        Parametric::TabGo => "1…9",
        Parametric::QuickJump => "lettre",
    };
    if mods.is_empty() {
        tail.to_string()
    } else {
        format!("{mods} {tail}")
    }
}

/// What the keys wanted would do: the cells it changes, and who has their keys.
struct Wanted {
    keys: String,
    shown: String,
    param: Option<Parametric>,
    cells: Vec<(Action, String)>,
    by: Vec<KeyHolder>,
    swap: bool,
}

fn wanted(
    scheme: KeyScheme,
    overrides: &Value,
    action: Action,
    slot: usize,
    raw: &str,
) -> Result<Wanted, KeyTry> {
    let refuse = |shown: String, reason| KeyTry::Refused { shown, reason };
    if refused_raw(raw) {
        return Err(refuse(shown_raw(raw), Refusal::Windows));
    }
    let Some(keys) = parse_keys(raw) else {
        return Err(refuse(raw.to_string(), Refusal::Invalid));
    };
    if !action.is_coded() {
        return Err(refuse(shown(&keys), Refusal::NotYet));
    }
    let param = CatalogLine::of(action).and_then(CatalogLine::parametric);
    if slot > 1 || (param.is_some() && slot != 0) {
        return Err(refuse(shown(&keys), Refusal::Slot));
    }
    let (cells, shown_keys) = match param {
        Some(p) => match block(p, &keys) {
            Some(cells) => (cells, block_shown(p, &keys)),
            None => return Err(refuse(shown(&keys), Refusal::Parametric)),
        },
        None => (vec![(action, keys.clone())], shown(&keys)),
    };
    for (a, k) in &cells {
        if let Some(reason) = refused(*a, k) {
            return Err(refuse(shown_keys, reason));
        }
    }
    let now = keys_by_action(scheme, overrides);
    if keys != QUIT_KEEPS && holds_quit_keeps(&now, action, slot) {
        return Err(refuse(shown_keys, Refusal::Quit));
    }
    let mut by = Vec::new();
    for (a, k) in &cells {
        for (b, ks) in &now {
            if b != a
                && !cells.iter().any(|(c, _)| c == b)
                && a.shares_a_place(*b)
                && ks.contains(k)
            {
                by.push(KeyHolder {
                    action: *b,
                    label: b.label().to_string(),
                    keys: k.clone(),
                    shown: shown(k),
                });
            }
        }
    }
    // « Échanger »: one other action, in Hold already (one not yet is only taken from,
    // decision 16), this one had a combination there, and the other can take it without
    // taking it from a third
    let old = keys_of(&now, action).get(slot).cloned();
    let swap = param.is_none()
        && by.len() == 1
        && by[0].action.is_coded()
        && old.as_ref().is_some_and(|old| {
            let other = by[0].action;
            *old != keys
                && refused(other, old).is_none()
                && !keys_of(&now, other).contains(old)
                && !now.iter().any(|(c, ks)| {
                    *c != other && *c != action && other.shares_a_place(*c) && ks.contains(old)
                })
        });
    Ok(Wanted {
        keys,
        shown: shown_keys,
        param,
        cells,
        by,
        swap,
    })
}

/// What `keys` (as a view sends it, `Ctrl+Shift+C`) given to `action`'s combination `slot`
/// (0 « Raccourci », 1 « Autre combinaison ») would do. Nothing changes.
pub fn try_key(
    scheme: KeyScheme,
    overrides: &Value,
    action: Action,
    slot: usize,
    keys: &str,
) -> KeyTry {
    match wanted(scheme, overrides, action, slot, keys) {
        Err(refused) => refused,
        Ok(w) if w.by.is_empty() => KeyTry::Free {
            keys: w.keys,
            shown: w.shown,
        },
        Ok(w) => KeyTry::Taken {
            keys: w.keys,
            shown: w.shown,
            by: w.by,
            swap: w.swap,
        },
    }
}

/// Gives `keys` to `action`'s combination `slot`, or takes it away (`None`, Retour arrière):
/// a block for a parametric line. Other actions that have it lose it (`Take`), or the one
/// other gets this action's old combination (`Swap`, when [`try_key`] offers it).
/// # Errors
/// What [`try_key`] says when the key cannot be given, or `Swap` is not offered: nothing
/// changes.
pub fn set_key(
    scheme: KeyScheme,
    overrides: &Value,
    action: Action,
    slot: usize,
    keys: Option<&str>,
    resolve: KeyResolve,
) -> Result<KeySet, KeyTry> {
    let before = keys_by_action(scheme, overrides);
    let mut after = before.clone();
    let param = CatalogLine::of(action).and_then(CatalogLine::parametric);
    let Some(raw) = keys else {
        if !action.is_coded() {
            return Err(KeyTry::Refused {
                shown: String::new(),
                reason: Refusal::NotYet,
            });
        }
        if holds_quit_keeps(&before, action, slot) {
            return Err(KeyTry::Refused {
                shown: shown(QUIT_KEEPS),
                reason: Refusal::Quit,
            });
        }
        let line = CatalogLine::of(action);
        for (a, ks) in &mut after {
            if param.is_some() && line.is_some_and(|l| l.has(*a)) {
                ks.clear();
            } else if *a == action && slot < ks.len() {
                ks.remove(slot);
            }
        }
        return Ok(KeySet {
            overrides: rewrite(scheme, overrides, &before, &after),
            keys: None,
            block: param.is_some(),
            taken: Vec::new(),
            swapped: None,
        });
    };
    let w = match wanted(scheme, overrides, action, slot, raw) {
        Ok(w) if resolve == KeyResolve::Swap && !w.swap => {
            return Err(try_key(scheme, overrides, action, slot, raw));
        }
        Ok(w) => w,
        Err(e) => return Err(e),
    };
    let old = keys_of(&before, action).get(slot).cloned();
    for (a, k) in &w.cells {
        let Some(list) = keys_mut(&mut after, *a) else {
            continue;
        };
        if w.param.is_some() {
            *list = vec![k.clone()];
        } else {
            list.retain(|x| x != k);
            if slot < list.len() {
                list[slot] = k.clone();
            } else {
                list.push(k.clone());
            }
        }
    }
    let mut taken: Vec<(Action, Vec<String>)> = Vec::new();
    for h in &w.by {
        if let Some(list) = keys_mut(&mut after, h.action) {
            let at = list.iter().position(|x| *x == h.keys);
            match (resolve, &old, at) {
                (KeyResolve::Swap, Some(old), Some(i)) => list[i] = old.clone(),
                _ => list.retain(|x| *x != h.keys),
            }
            let left = list.clone();
            match taken.iter_mut().find(|(a, _)| *a == h.action) {
                Some((_, l)) => *l = left,
                None => taken.push((h.action, left)),
            }
        }
    }
    let swapped = (resolve == KeyResolve::Swap).then(|| w.by[0].action);
    Ok(KeySet {
        overrides: rewrite(scheme, overrides, &before, &after),
        keys: Some(w.keys),
        block: w.param.is_some(),
        taken: if swapped.is_some() { Vec::new() } else { taken },
        swapped,
    })
}

/// `action`'s line (both actions of a line of two keys, a whole block) back to its scheme's
/// keys; an action that had one of them since loses it.
/// # Returns
/// The new `keymap`, and the actions that lost a key with what they have left.
pub fn reset_line(
    scheme: KeyScheme,
    overrides: &Value,
    action: Action,
) -> (Value, Vec<(Action, Vec<String>)>) {
    let before = keys_by_action(scheme, overrides);
    let defaults = defaults_by_action(scheme);
    let mut after = before.clone();
    let Some(line) = CatalogLine::of(action) else {
        return (overrides.clone(), Vec::new());
    };
    let mine: Vec<(Action, Vec<String>)> = defaults
        .iter()
        .filter(|(a, _)| line.has(*a))
        .cloned()
        .collect();
    let mut taken: Vec<(Action, Vec<String>)> = Vec::new();
    for (a, ks) in &mut after {
        if let Some((_, d)) = mine.iter().find(|(m, _)| m == a) {
            *ks = d.clone();
            continue;
        }
        let lost: Vec<String> = ks
            .iter()
            .filter(|k| {
                mine.iter()
                    .any(|(m, d)| m.shares_a_place(*a) && d.contains(k))
            })
            .cloned()
            .collect();
        if !lost.is_empty() {
            ks.retain(|k| !lost.contains(k));
            taken.push((*a, ks.clone()));
        }
    }
    (rewrite(scheme, overrides, &before, &after), taken)
}

/// The entries of `overrides` this Hold reads as an action's, by index.
fn entry_action(entry: &Value) -> Option<Action> {
    entry
        .get("action")
        .and_then(|a| serde_json::from_value::<Action>(a.clone()).ok())
}

/// `overrides` without the entries this Hold reads (« Tout rétablir », « Les abandonner »):
/// those it does not read stay as written.
pub fn drop_changes(overrides: &Value) -> Value {
    match overrides {
        Value::Array(list) => Value::Array(
            list.iter()
                .filter(|e| entry_action(e).is_none())
                .cloned()
                .collect(),
        ),
        Value::Null => Value::Array(Vec::new()),
        other => other.clone(),
    }
}

/// The scheme changed from `from` to `to`: with `keep`, the changes stay and win over the new
/// scheme; else they go ([`drop_changes`]).
/// # Returns
/// The new `keymap`, and how many keys of the new scheme the changes kept took.
pub fn scheme_switch(to: KeyScheme, overrides: &Value, keep: bool) -> (Value, usize) {
    if !keep {
        return (drop_changes(overrides), 0);
    }
    let entries: Vec<Action> = match overrides {
        Value::Array(list) => list.iter().filter_map(entry_action).collect(),
        _ => Vec::new(),
    };
    let now = keys_by_action(to, overrides);
    let displaced = defaults_by_action(to)
        .iter()
        .filter(|(a, _)| !entries.contains(a))
        .map(|(a, d)| d.iter().filter(|k| !keys_of(&now, *a).contains(k)).count())
        .sum();
    (overrides.clone(), displaced)
}

/// `overrides` written again so that its table is `after`: an entry with all its keys for
/// each action whose keys changed from `before`, in the place of its first entry, or at the
/// end; none for an action back to its scheme's keys. Other entries stay as written.
fn rewrite(
    scheme: KeyScheme,
    overrides: &Value,
    before: &[(Action, Vec<String>)],
    after: &[(Action, Vec<String>)],
) -> Value {
    let defaults = defaults_by_action(scheme);
    let mut list: Vec<Value> = match overrides {
        Value::Array(list) => list.clone(),
        _ => Vec::new(),
    };
    let mut want: Vec<(Action, Vec<String>)> = after
        .iter()
        .filter(|(a, ks)| keys_of(before, *a) != ks.as_slice())
        .cloned()
        .collect();
    // (a hand-written file may hold keys taken in ways the entries do not say: those are
    // written explicitly until the table is the one wanted)
    let mut explicit: Vec<Action> = Vec::new();
    for _ in 0..4 {
        for (a, ks) in &want {
            let entry = serde_json::json!({ "action": a, "keys": ks });
            let mut first = true;
            let at_default = ks.as_slice() == keys_of(&defaults, *a) && !explicit.contains(a);
            list.retain_mut(|e| {
                if entry_action(e) != Some(*a) {
                    return true;
                }
                if first && !at_default {
                    first = false;
                    *e = entry.clone();
                    return true;
                }
                false
            });
            if first && !at_default {
                list.push(entry);
            }
        }
        let got = keys_by_action(scheme, &Value::Array(list.clone()));
        want = after
            .iter()
            .filter(|(a, ks)| keys_of(&got, *a) != ks.as_slice())
            .map(|(a, ks)| (*a, ks.clone()))
            .collect();
        if want.is_empty() {
            break;
        }
        explicit.extend(want.iter().map(|(a, _)| *a));
    }
    Value::Array(list)
}
