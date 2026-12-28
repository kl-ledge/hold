//! The right-click menu's layout: which of Hold's own rows a menu gets, where they go among
//! Windows' rows, and which of Windows' rows are taken out (spec of lot 3, « Le menu
//! contextuel », and the mockup `Contexte.dc.html`).
//!
//! Pure: `hold-win` reads the top level of Windows' menu into [`WinRow`]s, asks [`layout`],
//! and applies the answer to the live menu. Windows' rows are never reordered, only taken
//! out; Hold's rows go in between.

use crate::groups::GroupBy;
use crate::messages::count_fr;
use crate::paste::PasteKind;
use crate::state::View;
use crate::tags::TagColor;

/// What a menu is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuFor {
    /// One file.
    File,
    /// One file of a flat view (Ctrl B): a file's rows, and « Aller au dossier du fichier ».
    FlatFile,
    /// One folder; `favorite` when it is already among the favourites.
    Folder {
        /// The folder is a favourite: « Retirer des favoris » instead of « Ajouter… ».
        favorite: bool,
    },
    /// Several entries (files, folders or both): how many.
    Many(usize),
    /// The empty part of the list: the open folder.
    Background {
        /// The tab's view, checked in « Affichage ▸ ».
        view: View,
        /// What the clipboard would paste: « Coller » (files), « Coller le texte », « Coller
        /// l'image », or « Coller » greyed. The engine fills it, by a cheap look.
        paste: PasteKind,
    },
    /// That many entries of an archive, none for its folder shown: Hold's rows alone, nothing of
    /// Windows'.
    Inside(usize),
    /// A menu of Hold's own rows only, given with the job (« Étiquette » or « Regrouper par »
    /// asked by a key, lot 8, decision 256): nothing of Windows'.
    Alone,
}

/// What one of Hold's rows does. Its number ([`HoldAction::id`]) is the row's command id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HoldAction {
    /// Ctrl X.
    Cut,
    /// Ctrl C.
    Copy,
    /// Ctrl V.
    Paste,
    /// Shift F6, in the list.
    Rename,
    /// F8, with its window.
    Delete,
    /// Ctrl Shift C.
    CopyPath,
    /// Ctrl Up.
    OpenInNewTab,
    /// Ctrl Left or Ctrl Right, by the pane's side.
    OpenInOtherPane,
    /// Adds the folder to the favourites.
    AddFavorite,
    /// Takes the folder out of the favourites.
    RemoveFavorite,
    /// Puts the program in the toolbar, by the window that adds one.
    AddShortcut,
    /// Ctrl F2.
    ViewDetails,
    /// Ctrl F1.
    ViewIcons,
    /// Ctrl R.
    Refresh,
    /// Enter, in an archive.
    Open,
    /// F3, in an archive.
    View,
    /// F5, in an archive.
    CopyToOther,
    /// « Étiquette › <couleur> » (lot 8): on the menu's entries, off them when every one has it.
    Tag(TagColor),
    /// « Étiquette › Sans étiquette » (lot 8).
    TagClear,
    /// « Regrouper par › … » (lot 8), on the menu's tab.
    GroupBy(GroupBy),
    /// « Aller au dossier du fichier », in a flat view.
    GoToFolder,
    /// « Comparer les deux fichiers » (decision 235), on two files of the disk.
    CompareFiles,
}

const ACTIONS: [HoldAction; 32] = [
    HoldAction::Cut,
    HoldAction::Copy,
    HoldAction::Paste,
    HoldAction::Rename,
    HoldAction::Delete,
    HoldAction::CopyPath,
    HoldAction::OpenInNewTab,
    HoldAction::OpenInOtherPane,
    HoldAction::AddFavorite,
    HoldAction::RemoveFavorite,
    HoldAction::ViewDetails,
    HoldAction::ViewIcons,
    HoldAction::Refresh,
    HoldAction::Open,
    HoldAction::View,
    HoldAction::CopyToOther,
    HoldAction::Tag(TagColor::Red),
    HoldAction::Tag(TagColor::Orange),
    HoldAction::Tag(TagColor::Yellow),
    HoldAction::Tag(TagColor::Green),
    HoldAction::Tag(TagColor::Blue),
    HoldAction::Tag(TagColor::Purple),
    HoldAction::TagClear,
    HoldAction::GroupBy(GroupBy::None),
    HoldAction::GroupBy(GroupBy::Type),
    HoldAction::GroupBy(GroupBy::Date),
    HoldAction::GroupBy(GroupBy::Size),
    HoldAction::GroupBy(GroupBy::Tag),
    HoldAction::GroupBy(GroupBy::Git),
    HoldAction::GoToFolder,
    HoldAction::CompareFiles,
    HoldAction::AddShortcut,
];

impl HoldAction {
    /// The row's command id: 1 and up (0 is a row that does nothing).
    pub fn id(self) -> u32 {
        ACTIONS
            .iter()
            .position(|a| *a == self)
            .map_or(0, |i| i as u32 + 1)
    }

    /// The action of a command id, `None` for 0 or an unknown one.
    pub fn from_id(id: u32) -> Option<Self> {
        ACTIONS.get((id as usize).checked_sub(1)?).copied()
    }
}

/// Where in Windows' menu a row is anchored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Anchor {
    /// The row of this canonical verb (`open`, `paste`…), compared without case.
    Verb(String),
    /// The menu's first block: the rows above its first separator (the file type's own
    /// commands, Open and Open with).
    FirstGroup,
}

/// Where one of Hold's rows goes (decisions of 2026-12-21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// At the very top, a block of its own.
    Top,
    /// Right before the anchor: before a verb's row in its block, or as a block of its own
    /// before the first block.
    Before(Anchor),
    /// Right after the anchor: after a verb's row in its block, or as a block of its own
    /// below the first block. A verb Windows' menu does not have counts as the first block.
    After(Anchor),
}

/// One of Hold's rows: a label, no icon, no shortcut (as rustyfiles' `ExtraItem`), extended
/// with a place, children, a check mark and a greyed state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraItem {
    /// The command id it comes back with ([`HoldAction::id`]); 0 for a row that does nothing.
    pub id: u32,
    /// The words shown.
    pub label: String,
    /// Where it goes. Rows that follow each other with the same place make one block; the
    /// place of children is not read.
    pub place: Place,
    /// Greyed out when false.
    pub enabled: bool,
    /// A check mark before it.
    pub checked: bool,
    /// A separator line instead of a row (inside a block).
    pub separator: bool,
    /// A submenu (« Affichage ▸ »).
    pub children: Vec<ExtraItem>,
    /// A colour tag's dot drawn before the label (lot 8, « Étiquette ▸ »).
    pub swatch: Option<TagColor>,
}

impl ExtraItem {
    /// An enabled row for `action`.
    pub fn action(action: HoldAction, label: &str, place: Place) -> Self {
        Self {
            id: action.id(),
            ..Self::plain(label, place)
        }
    }

    /// An enabled row that does nothing itself: a submenu's parent, or a heading once greyed.
    pub fn plain(label: &str, place: Place) -> Self {
        Self {
            id: 0,
            label: label.to_string(),
            place,
            enabled: true,
            checked: false,
            separator: false,
            children: Vec::new(),
            swatch: None,
        }
    }

    /// A separator inside a block placed at `place`.
    pub fn separator(place: Place) -> Self {
        Self {
            id: 0,
            label: String::new(),
            place,
            enabled: false,
            checked: false,
            separator: true,
            children: Vec::new(),
            swatch: None,
        }
    }

    /// The action this row does, if any.
    pub fn hold_action(&self) -> Option<HoldAction> {
        HoldAction::from_id(self.id)
    }
}

/// Windows' rows that Hold's own replace, by canonical verb: Cut, Copy, Paste, Delete,
/// Rename, Create shortcut (spec), and Copy as path, which Hold's « Copier le chemin » does.
pub const REMOVED_VERBS: [&str; 7] = [
    "cut",
    "copy",
    "paste",
    "delete",
    "rename",
    "link",
    "copyaspath",
];

/// The side, in pixels, of a colour's dot drawn in Windows' menu (« Étiquette ▸ »).
pub const SWATCH_SIZE: usize = 16;

/// A colour's dot for Windows' menu (lot 8, decision 254): [`SWATCH_SIZE`]² pixels, top row
/// first, each `[b, g, r, a]` with the colour premultiplied by its alpha, as a 32-bit bitmap of
/// a menu row wants. A 9 px disc in the middle, its edge smoothed; the light theme's colours of
/// the mockup (`.l8-dot`), since Windows' menu follows Windows' theme, not Hold's.
pub fn swatch_pixels(color: TagColor) -> Vec<[u8; 4]> {
    let [r, g, b] = match color {
        TagColor::Red => [0xd6, 0x4a, 0x3a],
        TagColor::Orange => [0xe0, 0x86, 0x2a],
        TagColor::Yellow => [0xd9, 0xb2, 0x2e],
        TagColor::Green => [0x4e, 0x9a, 0x5b],
        TagColor::Blue => [0x3f, 0x7c, 0xc6],
        TagColor::Purple => [0x8c, 0x5a, 0xc2],
    };
    let centre = SWATCH_SIZE as f32 / 2.0;
    let radius = 4.5_f32;
    let mut out = Vec::with_capacity(SWATCH_SIZE * SWATCH_SIZE);
    for y in 0..SWATCH_SIZE {
        for x in 0..SWATCH_SIZE {
            let (dx, dy) = (x as f32 + 0.5 - centre, y as f32 + 0.5 - centre);
            let cover = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            let a = (cover * 255.0).round() as u8;
            let pre = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
            out.push([pre(b), pre(g), pre(r), a]);
        }
    }
    out
}

/// Where the lot 8 rows go: a block of their own right before « Propriétés » (mockup of lot 8,
/// scenes 18 and 31); at the top of a menu of Hold's rows alone.
fn before_properties() -> Place {
    Place::Before(Anchor::Verb("properties".to_string()))
}

/// « Étiquette ▸ » (lot 8, decision 254): the six colours by their `names`, a dot each, ticked
/// when every entry of the menu has it (`on`), then « Sans étiquette ».
pub fn tag_rows(names: &[String; 6], on: [bool; 6]) -> Vec<ExtraItem> {
    let mut rows: Vec<ExtraItem> = TagColor::ALL
        .iter()
        .zip(names)
        .zip(on)
        .map(|((&color, name), checked)| {
            let mut row = ExtraItem::action(HoldAction::Tag(color), &menu_text(name), Place::Top);
            row.checked = checked;
            row.swatch = Some(color);
            row
        })
        .collect();
    rows.push(ExtraItem::separator(Place::Top));
    rows.push(ExtraItem::action(
        HoldAction::TagClear,
        "Sans étiquette",
        Place::Top,
    ));
    rows
}

/// A name the person gave, as a row of Windows' menu shows it: `&` doubled (alone, it marks the
/// access key and vanishes) and tabs taken out (a tab starts the row's shortcut text).
fn menu_text(name: &str) -> String {
    name.replace('\t', "").replace('&', "&&")
}

/// « Regrouper par ▸ » (lot 8, decision 110): the choices, the tab's own ticked.
pub fn group_rows(current: GroupBy) -> Vec<ExtraItem> {
    [
        (GroupBy::None, "Rien"),
        (GroupBy::Type, "Type"),
        (GroupBy::Date, "Date de modification"),
        (GroupBy::Size, "Taille"),
        (GroupBy::Tag, "Étiquette"),
        (GroupBy::Git, "État Git"),
    ]
    .into_iter()
    .map(|(by, label)| {
        let mut row = ExtraItem::action(HoldAction::GroupBy(by), label, Place::Top);
        row.checked = by == current;
        row
    })
    .collect()
}

/// « Comparer les deux fichiers » (decision 235), at the top of the block of « Étiquette ▸ ».
pub fn compare_files_row() -> ExtraItem {
    ExtraItem::action(
        HoldAction::CompareFiles,
        "Comparer les deux fichiers",
        before_properties(),
    )
}

/// « Ajouter aux raccourcis… », on a program, at the top of the block of « Étiquette ▸ ».
pub fn add_shortcut_row() -> ExtraItem {
    ExtraItem::action(
        HoldAction::AddShortcut,
        "Ajouter aux raccourcis…",
        before_properties(),
    )
}

/// `children` under `label` as a submenu, a block of its own before « Propriétés ».
pub fn submenu(label: &str, children: Vec<ExtraItem>) -> Vec<ExtraItem> {
    let mut parent = ExtraItem::plain(label, before_properties());
    parent.children = children;
    vec![parent, ExtraItem::separator(before_properties())]
}

/// Hold's rows for a menu, in the mockup's order (spec, « Le menu contextuel »).
pub fn extras_for(target: MenuFor) -> Vec<ExtraItem> {
    use HoldAction as A;
    let first = || Place::After(Anchor::FirstGroup);
    let edit = |rename: bool, path: &str| {
        let mut rows = vec![
            ExtraItem::action(A::Cut, "Couper", first()),
            ExtraItem::action(A::Copy, "Copier", first()),
        ];
        if rename {
            rows.push(ExtraItem::action(A::Rename, "Renommer", first()));
        }
        rows.push(ExtraItem::action(A::Delete, "Supprimer", first()));
        rows.push(ExtraItem::action(A::CopyPath, path, first()));
        rows
    };
    // the greyed heading of a menu for several entries
    let count = |n: usize| {
        let noun = if n <= 1 { "élément" } else { "éléments" };
        let mut count = ExtraItem::plain(&format!("{} {noun}", count_fr(n as u64)), Place::Top);
        count.enabled = false;
        count
    };
    match target {
        MenuFor::Alone => Vec::new(),
        MenuFor::File => edit(true, "Copier le chemin"),
        MenuFor::FlatFile => {
            // (at the very top: the flat view's own row, decision 8 of its spec)
            let mut rows = vec![ExtraItem::action(
                A::GoToFolder,
                "Aller au dossier du fichier",
                Place::Top,
            )];
            rows.extend(edit(true, "Copier le chemin"));
            rows
        }
        MenuFor::Many(n) => {
            let mut rows = vec![count(n)];
            rows.extend(edit(false, "Copier les chemins"));
            rows
        }
        MenuFor::Folder { favorite } => {
            let after_open = || Place::After(Anchor::Verb("open".to_string()));
            let mut rows = vec![
                ExtraItem::action(
                    A::OpenInNewTab,
                    "Ouvrir dans un nouvel onglet",
                    after_open(),
                ),
                ExtraItem::action(
                    A::OpenInOtherPane,
                    "Ouvrir dans l'autre volet",
                    after_open(),
                ),
                if favorite {
                    ExtraItem::action(A::RemoveFavorite, "Retirer des favoris", first())
                } else {
                    ExtraItem::action(A::AddFavorite, "Ajouter aux favoris", first())
                },
                ExtraItem::separator(first()),
            ];
            rows.extend(edit(true, "Copier le chemin"));
            rows
        }
        MenuFor::Inside(n) => {
            let copy = |label| ExtraItem::action(A::CopyPath, label, first());
            let out = ExtraItem::action(A::CopyToOther, "Copier vers l'autre volet", first());
            match n {
                0 => vec![copy("Copier le chemin")],
                1 => vec![
                    ExtraItem::action(A::Open, "Ouvrir", Place::Top),
                    ExtraItem::action(A::View, "Voir", Place::Top),
                    out,
                    copy("Copier le chemin"),
                ],
                _ => vec![count(n), out, copy("Copier les chemins")],
            }
        }
        MenuFor::Background { view, paste: kind } => {
            let mut details = ExtraItem::action(A::ViewDetails, "Détails", Place::Top);
            details.checked = view == View::Details;
            let mut icons = ExtraItem::action(A::ViewIcons, "Icônes", Place::Top);
            icons.checked = view == View::Icons;
            let mut shown = ExtraItem::plain("Affichage", Place::Top);
            shown.children = vec![details, icons];
            let mut paste = ExtraItem::action(
                A::Paste,
                kind.label(),
                Place::Before(Anchor::Verb("paste".to_string())),
            );
            paste.enabled = kind != PasteKind::Nothing;
            vec![
                shown,
                ExtraItem::action(A::Refresh, "Actualiser", Place::Top),
                paste,
            ]
        }
    }
}

/// A top-level row of Windows' menu, as [`layout`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WinRow {
    /// Its canonical verb, empty when the handler gives none.
    pub verb: String,
    /// Its words (for tests and the trace only).
    pub label: String,
    /// A separator line.
    pub separator: bool,
}

/// One row of the laid-out menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Windows' row of that index in the list given to [`layout`].
    Windows(usize),
    /// Hold's row of that index in the extras given to [`layout`] (never a separator one).
    Extra(usize),
    /// A separator Hold adds.
    Separator,
}

/// The laid-out menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// The rows, top to bottom. Windows' rows keep their order.
    pub slots: Vec<Slot>,
    /// Windows' rows taken out (duplicates of Hold's, separators left doubled or at an
    /// end), ascending.
    pub removed: Vec<usize>,
}

/// Lays out Hold's `extras` among Windows' `rows`.
pub fn layout(rows: &[WinRow], extras: &[ExtraItem]) -> Layout {
    let duplicate =
        |r: &WinRow| !r.separator && REMOVED_VERBS.iter().any(|v| r.verb.eq_ignore_ascii_case(v));
    let mut removed: Vec<usize> = (0..rows.len()).filter(|i| duplicate(&rows[*i])).collect();
    let kept: Vec<usize> = (0..rows.len()).filter(|i| !duplicate(&rows[*i])).collect();
    // where a row of Windows' (kept or not) stands among the kept ones
    let at = |i: usize| kept.partition_point(|k| *k < i);
    // the end of the first block: the first separator below a row
    let first_block_end = kept
        .iter()
        .enumerate()
        .skip_while(|(_, i)| rows[**i].separator)
        .find(|(_, i)| rows[**i].separator)
        .map_or(kept.len(), |(n, _)| n);
    let verb_row = |verb: &str| {
        rows.iter()
            .position(|r| !r.separator && r.verb.eq_ignore_ascii_case(verb))
    };

    // Hold's blocks: what goes before the kept row of each position (the last one: at the end)
    let mut inserted: Vec<Vec<Slot>> = vec![Vec::new(); kept.len() + 1];
    let mut start = 0;
    while start < extras.len() {
        let place = &extras[start].place;
        let end = start
            + extras[start..]
                .iter()
                .take_while(|e| e.place == *place)
                .count();
        let block = (start..end).map(|i| {
            if extras[i].separator {
                Slot::Separator
            } else {
                Slot::Extra(i)
            }
        });
        // (where it goes, and whether it is a block of its own: a separator on each side)
        let (to, own) = match place {
            Place::Top | Place::Before(Anchor::FirstGroup) => (0, true),
            Place::After(Anchor::FirstGroup) => (first_block_end, true),
            Place::Before(Anchor::Verb(v)) | Place::After(Anchor::Verb(v)) => match verb_row(v) {
                Some(i) => {
                    let after = matches!(place, Place::After(_)) && !duplicate(&rows[i]);
                    (at(i) + usize::from(after), false)
                }
                None => (first_block_end, true),
            },
        };
        let slots = &mut inserted[to];
        if own {
            slots.push(Slot::Separator);
        }
        slots.extend(block);
        if own {
            slots.push(Slot::Separator);
        }
        start = end;
    }

    let mut slots: Vec<Slot> = Vec::with_capacity(rows.len() + extras.len() + 4);
    for (n, before) in inserted.into_iter().enumerate() {
        slots.extend(before);
        if let Some(&i) = kept.get(n) {
            slots.push(Slot::Windows(i));
        }
    }
    // no separator at an end or after another
    let is_separator = |s: &Slot| match *s {
        Slot::Separator => true,
        Slot::Windows(i) => rows[i].separator,
        Slot::Extra(_) => false,
    };
    let mut tidy: Vec<Slot> = Vec::with_capacity(slots.len());
    for s in slots {
        if is_separator(&s) && tidy.last().is_none_or(is_separator) {
            if let Slot::Windows(i) = s {
                removed.push(i);
            }
            continue;
        }
        tidy.push(s);
    }
    while tidy.last().is_some_and(is_separator) {
        if let Some(Slot::Windows(i)) = tidy.pop() {
            removed.push(i);
        }
    }
    removed.sort_unstable();
    Layout {
        slots: tidy,
        removed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(verb: &str, label: &str) -> WinRow {
        WinRow {
            verb: verb.to_string(),
            label: label.to_string(),
            separator: false,
        }
    }

    fn sep() -> WinRow {
        WinRow {
            verb: String::new(),
            label: String::new(),
            separator: true,
        }
    }

    /// The menu as words: `-` for a separator, `[x]` before a checked row, `(…)` around a
    /// greyed one, ` ▸ a, b` after a row with children.
    fn words(rows: &[WinRow], extras: &[ExtraItem]) -> Vec<String> {
        let laid = layout(rows, extras);
        laid.slots
            .iter()
            .map(|s| match *s {
                Slot::Windows(i) if rows[i].separator => "-".to_string(),
                Slot::Windows(i) => rows[i].label.clone(),
                Slot::Separator => "-".to_string(),
                Slot::Extra(i) => extra_words(&extras[i]),
            })
            .collect()
    }

    fn extra_words(e: &ExtraItem) -> String {
        let mut s = e.label.clone();
        if e.checked {
            s = format!("[x] {s}");
        }
        if !e.enabled {
            s = format!("({s})");
        }
        if !e.children.is_empty() {
            let kids: Vec<String> = e.children.iter().map(extra_words).collect();
            s = format!("{s} ▸ {}", kids.join(", "));
        }
        s
    }

    /// Windows 11's classic menu for a text file, with Notepad++, 7-Zip and Send to.
    fn windows_file() -> Vec<WinRow> {
        vec![
            row("open", "Ouvrir"),
            row("openas", "Ouvrir avec"),
            sep(),
            row("", "Modifier avec Notepad++"),
            row("Windows.ModernShare", "Partager"),
            row("", "7-Zip"),
            row("sendto", "Envoyer vers"),
            sep(),
            row("cut", "Couper"),
            row("copy", "Copier"),
            row("copyaspath", "Copier en tant que chemin d'accès"),
            sep(),
            row("link", "Créer un raccourci"),
            row("delete", "Supprimer"),
            row("rename", "Renommer"),
            sep(),
            row("properties", "Propriétés"),
        ]
    }

    #[test]
    fn layout_one_file() {
        assert_eq!(
            words(&windows_file(), &extras_for(MenuFor::File)),
            [
                "Ouvrir",
                "Ouvrir avec",
                "-",
                "Couper",
                "Copier",
                "Renommer",
                "Supprimer",
                "Copier le chemin",
                "-",
                "Modifier avec Notepad++",
                "Partager",
                "7-Zip",
                "Envoyer vers",
                "-",
                "Propriétés",
            ]
        );
    }

    #[test]
    fn layout_many() {
        let windows = vec![
            row("open", "Ouvrir"),
            sep(),
            row("Windows.ModernShare", "Partager"),
            row("", "7-Zip"),
            row("sendto", "Envoyer vers"),
            sep(),
            row("cut", "Couper"),
            row("copy", "Copier"),
            sep(),
            row("delete", "Supprimer"),
            sep(),
            row("properties", "Propriétés"),
        ];
        assert_eq!(
            words(&windows, &extras_for(MenuFor::Many(3))),
            [
                "(3 éléments)",
                "-",
                "Ouvrir",
                "-",
                "Couper",
                "Copier",
                "Supprimer",
                "Copier les chemins",
                "-",
                "Partager",
                "7-Zip",
                "Envoyer vers",
                "-",
                "Propriétés",
            ]
        );
        // (French thousands)
        assert_eq!(
            extras_for(MenuFor::Many(1248))[0].label,
            "1\u{a0}248 éléments"
        );
    }

    #[test]
    fn layout_folder() {
        let windows = vec![
            row("open", "Ouvrir"),
            sep(),
            row("opennewterminal", "Ouvrir dans le Terminal"),
            row("", "Accorder l'accès à"),
            row("", "7-Zip"),
            row("sendto", "Envoyer vers"),
            sep(),
            row("cut", "Couper"),
            row("copy", "Copier"),
            sep(),
            row("link", "Créer un raccourci"),
            row("delete", "Supprimer"),
            row("rename", "Renommer"),
            sep(),
            row("properties", "Propriétés"),
        ];
        let expected_with = |favorite: &str| {
            vec![
                "Ouvrir".to_string(),
                "Ouvrir dans un nouvel onglet".into(),
                "Ouvrir dans l'autre volet".into(),
                "-".into(),
                favorite.into(),
                "-".into(),
                "Couper".into(),
                "Copier".into(),
                "Renommer".into(),
                "Supprimer".into(),
                "Copier le chemin".into(),
                "-".into(),
                "Ouvrir dans le Terminal".into(),
                "Accorder l'accès à".into(),
                "7-Zip".into(),
                "Envoyer vers".into(),
                "-".into(),
                "Propriétés".into(),
            ]
        };
        assert_eq!(
            words(&windows, &extras_for(MenuFor::Folder { favorite: false })),
            expected_with("Ajouter aux favoris")
        );
        assert_eq!(
            words(&windows, &extras_for(MenuFor::Folder { favorite: true })),
            expected_with("Retirer des favoris")
        );
    }

    /// The background menu of a folder, as `IShellFolder::CreateViewObject` gives it.
    fn windows_background() -> Vec<WinRow> {
        vec![
            row("paste", "Coller"),
            sep(),
            row("opennewterminal", "Ouvrir dans le Terminal"),
            sep(),
            row("", "Nouveau"),
            sep(),
            row("properties", "Propriétés"),
        ]
    }

    #[test]
    fn layout_background() {
        let background = |view, paste| {
            words(
                &windows_background(),
                &extras_for(MenuFor::Background { view, paste }),
            )
        };
        assert_eq!(
            background(View::Details, PasteKind::Files),
            [
                "Affichage ▸ [x] Détails, Icônes",
                "Actualiser",
                "-",
                "Coller",
                "-",
                "Ouvrir dans le Terminal",
                "-",
                "Nouveau",
                "-",
                "Propriétés",
            ]
        );
        let greyed = background(View::Icons, PasteKind::Nothing);
        assert_eq!(greyed[0], "Affichage ▸ Détails, [x] Icônes");
        assert_eq!(greyed[3], "(Coller)", "greyed with nothing to paste");
        // a text or a picture without files: what the paste writes
        assert_eq!(
            background(View::Details, PasteKind::Text)[3],
            "Coller le texte"
        );
        assert_eq!(
            background(View::Details, PasteKind::Image)[3],
            "Coller l'image"
        );
    }

    #[test]
    fn windows_duplicates_removed() {
        let rows = windows_file();
        let laid = layout(&rows, &extras_for(MenuFor::File));
        let removed: Vec<&str> = laid
            .removed
            .iter()
            .filter(|i| !rows[**i].separator)
            .map(|i| rows[*i].verb.as_str())
            .collect();
        assert_eq!(
            removed,
            ["cut", "copy", "copyaspath", "link", "delete", "rename"]
        );
        // Windows' rows left keep their order, and nothing is both kept and removed
        let kept: Vec<usize> = laid
            .slots
            .iter()
            .filter_map(|s| match s {
                Slot::Windows(i) => Some(*i),
                _ => None,
            })
            .collect();
        assert!(kept.windows(2).all(|w| w[0] < w[1]));
        assert!(kept.iter().all(|i| !laid.removed.contains(i)));
        assert_eq!(kept.len() + laid.removed.len(), rows.len());
        // verbs compared without case; separators never doubled nor at an end
        let shouty = vec![
            row("open", "Ouvrir"),
            sep(),
            row("Delete", "Supprimer"),
            sep(),
            sep(),
        ];
        assert_eq!(words(&shouty, &[]), ["Ouvrir"]);
    }

    #[test]
    fn a_missing_anchor_is_the_first_block_and_an_empty_menu_takes_hold_alone() {
        let paste_only = vec![
            row("open", "Ouvrir"),
            sep(),
            row("properties", "Propriétés"),
        ];
        let extras = [ExtraItem::action(
            HoldAction::Paste,
            "Coller",
            Place::Before(Anchor::Verb("paste".into())),
        )];
        assert_eq!(
            words(&paste_only, &extras),
            ["Ouvrir", "-", "Coller", "-", "Propriétés"]
        );
        assert_eq!(words(&[], &extras_for(MenuFor::File))[0], "Couper");
        assert_eq!(
            words(&[], &extras_for(MenuFor::File)).last().unwrap(),
            "Copier le chemin"
        );
    }

    #[test]
    fn action_ids_round_trip() {
        for a in ACTIONS {
            assert!(a.id() > 0);
            assert_eq!(HoldAction::from_id(a.id()), Some(a));
        }
        assert_eq!(HoldAction::from_id(0), None);
        assert_eq!(HoldAction::from_id(99), None);
        let rows = extras_for(MenuFor::Background {
            view: View::Details,
            paste: PasteKind::Files,
        });
        assert_eq!(
            rows[0].children[1].hold_action(),
            Some(HoldAction::ViewIcons)
        );
    }
}
