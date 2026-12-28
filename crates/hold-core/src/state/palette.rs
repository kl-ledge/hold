//! La palette de commandes (Ctrl K, issue 24): the actions of the catalogue Hold does, each with
//! its key of the moment and, when it can do nothing here, why; and the last ones run from it.
//! The text typed, the search in the names and the cursor are the view's.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{Core, Effects, NO_DISK_USAGE, ShortcutView, View};
use crate::keymap::{Action, CATALOG, CatalogLine, KeyCategory, shown};
use crate::remote::RemoteLocation;
use crate::settings::PALETTE_RECENT;

/// Why an action can do nothing here.
mod why {
    pub const NO_MEASURE: &str = "Ouvrez d’abord l’utilisation du disque";
    pub const NOT_IN_ARCHIVE: &str = "Pas dans une archive";
    pub const NO_COPY_WINDOW: &str = "La fenêtre de copie n’est pas ouverte";
    pub const NO_COPY: &str = "Aucune copie en cours";
    pub const LINE_HIDDEN: &str = "La ligne de commande est masquée";
    pub const NOT_IN_LINE: &str = "La ligne de commande n’a pas le clavier";
    pub const NO_CLOSED_TAB: &str = "Aucun onglet fermé";
    pub const TAB_LOCKED: &str = "L’onglet est verrouillé";
    pub const ONE_TAB: &str = "Un seul onglet";
    pub const NO_UNDO: &str = "Rien à annuler";
    pub const NO_REDO: &str = "Rien à rétablir";
    pub const NOT_REMOTE: &str = "Ce volet n’est pas une connexion";
    pub const ONLY_ICONS: &str = "Vue Icônes seulement";
    pub const NO_SEARCH: &str = "La recherche n’est pas ouverte";
    pub const NO_PREVIEW: &str = "Aucun aperçu ouvert";
    pub const NO_MEDIA: &str = "Ni vidéo ni son dans l’aperçu";
    pub const NO_VIEWER: &str = "La visionneuse n’est pas ouverte";
}

/// The palette as the view draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteView {
    /// Every action, in the catalogue's order.
    pub lines: Vec<PaletteLine>,
    /// The last actions run from it, the most recent first: their places in `lines`.
    pub recent: Vec<u32>,
    /// The programs of the toolbar, found by their name.
    pub programs: Vec<ShortcutView>,
}

/// An action of the palette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteLine {
    /// What it runs.
    pub action: Action,
    /// Its name: the catalogue's, one of its two halves for a line of two keys.
    pub label: String,
    /// Its category's title.
    pub category: String,
    /// Its key of the moment as a person reads it (`Ctrl Maj U`); empty without one.
    pub keys: String,
    /// Why it can do nothing here (« Un seul onglet »); empty when it can.
    pub off: String,
}

/// The two names of a line of two keys, whose actions differ; `None` for the others.
fn halves(line: &CatalogLine) -> Option<[&'static str; 2]> {
    Some(match line.action {
        Action::PageUp => ["Page précédente", "Page suivante"],
        Action::Up => ["Entrée au-dessus", "Entrée en dessous"],
        Action::Left => [
            "Entrée à gauche (vue Icônes)",
            "Entrée à droite (vue Icônes)",
        ],
        Action::MarkUp => [
            "Étendre la sélection vers le haut",
            "Étendre la sélection vers le bas",
        ],
        Action::ZoomIn => ["Zoom avant", "Zoom arrière"],
        _ => return None,
    })
}

/// The actions listed: done by Hold, but the palette itself, and the two lines that wait for a
/// digit or a letter.
pub(super) fn listed() -> impl Iterator<Item = (Action, &'static str, KeyCategory)> {
    CATALOG
        .iter()
        .filter(|l| !l.not_yet() && l.parametric().is_none() && l.action != Action::CommandPalette)
        .flat_map(|l| match (halves(l), l.second) {
            (Some([a, b]), Some(second)) => {
                vec![(l.action, a, l.category), (second, b, l.category)]
            }
            _ => vec![(l.action, l.label, l.category)],
        })
}

/// An action as `settings.json` writes it (`multiRename`).
fn written(action: Action) -> Option<String> {
    serde_json::to_value(action).ok()?.as_str().map(Into::into)
}

/// The actions `settings.json` names, those Hold does not list left out, never one twice.
pub(super) fn read_recent(names: &[String]) -> Vec<Action> {
    let mut seen = HashSet::new();
    names
        .iter()
        .filter_map(|n| serde_json::from_value(n.as_str().into()).ok())
        .filter(|a| listed().any(|(l, ..)| l == *a) && seen.insert(*a))
        .take(PALETTE_RECENT)
        .collect()
}

impl Core {
    /// Ctrl K: opens the palette over the panes, or closes it.
    pub(super) fn palette_toggle(&mut self) {
        if self.palette {
            self.palette = false;
            return;
        }
        if self.dialog_view().is_some() || self.compare_files.is_some() {
            return;
        }
        self.begin();
        self.palette = true;
    }

    /// The palette closes: `ran` is the action chosen in it, that the view runs next (many are
    /// the view's own); `None` for Échap or a click elsewhere.
    pub fn palette_close(&mut self, ran: Option<Action>) -> Effects {
        let open = std::mem::take(&mut self.palette);
        if let Some(action) = ran.filter(|a| open && listed().any(|(l, ..)| l == *a)) {
            self.palette_recent.retain(|a| *a != action);
            self.palette_recent.insert(0, action);
            self.palette_recent.truncate(PALETTE_RECENT);
        }
        Effects::default()
    }

    /// The last actions run, as `settings.json` keeps them.
    pub(super) fn palette_recent_written(&self) -> Vec<String> {
        self.palette_recent
            .iter()
            .copied()
            .filter_map(written)
            .collect()
    }

    pub(crate) fn palette_view(&self) -> Option<PaletteView> {
        if !self.palette {
            return None;
        }
        let lines: Vec<PaletteLine> = listed()
            .map(|(action, label, category)| PaletteLine {
                action,
                label: label.into(),
                category: category.label().into(),
                keys: self
                    .keymap
                    .iter()
                    .find(|b| b.action == action)
                    .map(|b| shown(&b.keys))
                    .unwrap_or_default(),
                off: self
                    .palette_off(action, category)
                    .unwrap_or_default()
                    .into(),
            })
            .collect();
        let recent = self
            .palette_recent
            .iter()
            .filter_map(|a| lines.iter().position(|l| l.action == *a))
            .map(|i| i as u32)
            .collect();
        Some(PaletteView {
            lines,
            recent,
            programs: self.shortcut_programs(),
        })
    }

    /// Why `action` can do nothing here, for those that would do nothing without a word, or only
    /// say no in the alert line; `None` when it can, or when only running it tells.
    pub(super) fn palette_off(
        &self,
        action: Action,
        category: KeyCategory,
    ) -> Option<&'static str> {
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        let one_tab = self.panes[p].tabs.len() == 1;
        let quick = self.preview.quick;
        match action {
            Action::DiskUsage
                if self.disk_usage.is_none()
                    && (self.on_server(p, t) || tab.shows_results() || self.in_archive(p, t)) =>
            {
                Some(NO_DISK_USAGE)
            }
            Action::FindDuplicates if self.disk_usage.is_none() => Some(why::NO_MEASURE),
            Action::Compress
            | Action::MultiRename
            | Action::CreateLink
            | Action::Duplicate
            | Action::CompareFiles
            | Action::Tag
                if self.in_archive(p, t) =>
            {
                Some(why::NOT_IN_ARCHIVE)
            }
            Action::Queue => Some(why::NO_COPY_WINDOW),
            Action::PauseAll if !self.has_copies(false) => Some(why::NO_COPY),
            Action::CancelCurrent if !self.has_copies(true) => Some(why::NO_COPY),
            Action::CommandLine
            | Action::InsertName
            | Action::InsertPath
            | Action::InsertPanePath
            | Action::CommandHistory
                if !self.prefs.command_line.visible =>
            {
                Some(why::LINE_HIDDEN)
            }
            // (the palette opened from the line has given its keyboard to the list)
            Action::Complete | Action::ClearLine => Some(why::NOT_IN_LINE),
            Action::TabReopen if self.panes[p].closed.is_empty() => Some(why::NO_CLOSED_TAB),
            Action::TabClose if tab.locked => Some(why::TAB_LOCKED),
            // (with two panes, the pane closes with its only tab)
            Action::TabClose if one_tab && (self.shown() < 2 || quick) => Some(why::ONE_TAB),
            Action::TabCloseOthers if one_tab => Some(why::ONE_TAB),
            Action::Undo if !self.can_undo() => Some(why::NO_UNDO),
            Action::Redo if !self.can_redo() => Some(why::NO_REDO),
            Action::Disconnect if RemoteLocation::from_path(tab.path()).is_none() => {
                Some(why::NOT_REMOTE)
            }
            Action::Left | Action::Right if tab.view != View::Icons => Some(why::ONLY_ICONS),
            Action::SearchStop => {
                let running = tab.results.as_ref().is_some_and(|r| r.running());
                (!running).then_some(why::NO_SEARCH)
            }
            Action::SearchEverywhere
            | Action::AdvancedSearch
            | Action::AdvancedSearchContent
            | Action::QuickFilter => None,
            _ if category == KeyCategory::Search => Some(why::NO_SEARCH),
            _ if category == KeyCategory::Preview && !quick => Some(why::NO_PREVIEW),
            Action::FocusPreview
            | Action::ScrollPageUp
            | Action::ScrollPageDown
            | Action::ScrollTop
            | Action::ScrollBottom => None,
            Action::MediaPlay | Action::MediaBack | Action::MediaForward | Action::MediaMute => {
                (!self.quick_has_media()).then_some(why::NO_MEDIA)
            }
            // (over the panes, the viewer would have the keys: the palette does not open there)
            _ if category == KeyCategory::Preview => Some(why::NO_VIEWER),
            _ => None,
        }
    }
}
