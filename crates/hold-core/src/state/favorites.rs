//! The favourites' intents: a favourite chosen in a pane's menu, « Ajouter le dossier
//! courant » and « Retirer des favoris ». Ctrl D only opens the menu, in the view.

use std::path::{Path, PathBuf};

use super::{Core, Effects};
use crate::favorites;
use crate::listing::TabId;
use crate::path;

/// A change to the written favourites ([`favorites::add`], [`favorites::remove`]).
type Edit = fn(&mut serde_json::Value, &Path, &dyn Fn(&str) -> Option<PathBuf>);

impl Core {
    /// A favourite chosen in the menu of the pane whose active tab is `tab`: its folder opens
    /// there, and that pane becomes the active one (a locked tab opens it in a new tab). The
    /// path is read as the path line reads it; a folder that is gone gives « Ce dossier
    /// n'existe plus : … » when its listing fails.
    pub fn favorite_open(&mut self, tab: TabId, path: &str) -> Effects {
        self.navigate(tab, path)
    }

    /// « Ajouter le dossier courant », in the menu of the pane whose active tab is `tab`.
    pub fn favorite_add(&mut self, tab: TabId) -> Effects {
        self.edit_favorites(tab, |written, dir, resolve| {
            favorites::add(written, dir, resolve);
        })
    }

    /// « Retirer des favoris », in the menu of the pane whose active tab is `tab`.
    pub fn favorite_remove(&mut self, tab: TabId) -> Effects {
        self.edit_favorites(tab, favorites::remove)
    }

    fn edit_favorites(&mut self, tab: TabId, edit: Edit) -> Effects {
        let mut fx = Effects::default();
        let Some((p, t)) = self.locate(tab) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        let dir = self.tab(p, t).path().to_path_buf();
        self.edit_favorite(&dir, edit, &mut fx);
        self.follow_preview(&mut fx);
        fx
    }

    /// Adds folder `dir` to the favourites, or takes it out (the right-click menu of a
    /// folder: « Ajouter aux favoris », « Retirer des favoris »).
    pub(super) fn favorite_dir(&mut self, dir: &Path, add: bool, fx: &mut Effects) {
        if add {
            self.edit_favorite(
                dir,
                |written, dir, resolve| {
                    favorites::add(written, dir, resolve);
                },
                fx,
            );
        } else {
            self.edit_favorite(dir, favorites::remove, fx);
        }
    }

    /// Whether folder `dir` is among the favourites.
    pub(super) fn is_favorite(&self, dir: &Path) -> bool {
        let vars = self.env.vars.clone();
        let resolve = move |text: &str| path::clean(&vars.expand(text.trim()));
        favorites::contains(&favorites::read(&self.favorites).0, dir, &resolve)
    }

    /// Changes the favourites from the files window. Paramètres' Annuler would put back the
    /// whole list, this change lost with it: it is given up.
    fn edit_favorite(&mut self, dir: &Path, edit: Edit, fx: &mut Effects) {
        let vars = self.env.vars.clone();
        let resolve = move |text: &str| path::clean(&vars.expand(text.trim()));
        edit(&mut self.favorites, dir, &resolve);
        self.drop_favorites_undo();
        self.check_favorites(fx);
    }

    /// How Hold reads a favourite's path: variables expanded, then cleaned as the path line
    /// cleans a path.
    pub(crate) fn favorite_path(&self, text: &str) -> Option<PathBuf> {
        path::clean(&self.env.vars.expand(text.trim()))
    }
}
