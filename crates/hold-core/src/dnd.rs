//! The drag and drop rule: what a drop does and what it refuses, as the drag picture says it.
//!
//! The rule is Explorer's (decision 21): on the same volume a drop moves, onto another it copies;
//! Ctrl copies, Shift moves, Alt makes shortcuts. Into an archive that can be written a drop always
//! copies. Ported from rustyfiles' `rf-win/dnd.rs` (`transfer_with`, `is_invalid_drop_as`), without
//! its copy-only marks and its plain-drag setting, which Hold does not have.
//!
//! Pure: no Windows, no file system. The window's drop target and `SHDoDragDrop` live in
//! `hold-win`; the copy queue is started by the state.

use std::path::{Path, PathBuf};

use crate::{messages, path};

/// What a drop does with the items dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DropEffect {
    /// Copies them (another volume, Ctrl, or into an archive).
    Copy,
    /// Moves them (the same volume, or Shift).
    Move,
    /// Makes a `.lnk` shortcut to each (Alt).
    Link,
}

/// The keys held when the drop happens (or while the drag hovers).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DropKeys {
    /// Ctrl: copy.
    pub ctrl: bool,
    /// Shift: move.
    pub shift: bool,
    /// Alt: make shortcuts.
    pub alt: bool,
}

/// The keys and the button held now, as the page asks at each step of a drag over Hold
/// (decision 158): the page's own events do not see them while Windows drags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DragKeys {
    /// Ctrl.
    pub ctrl: bool,
    /// Shift.
    pub shift: bool,
    /// Alt.
    pub alt: bool,
    /// The secondary button (the right one, or the left one with the buttons swapped): a drag
    /// with it asks what to do at the drop.
    pub right: bool,
}

/// Where the drop lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropTarget {
    /// A folder on disk: a pane's folder, a folder of a row, a tab, a drive or a favorite.
    Folder(PathBuf),
    /// A folder inside an archive (`path` is the archive's folder as the pane shows it).
    Archive {
        /// The folder inside the archive, as the pane shows it.
        path: PathBuf,
        /// Whether Hold can write this archive (a `.zip` it is allowed to change).
        writable: bool,
    },
    /// A list of search results: it holds no folder of its own.
    Results,
    /// A server's list of shares (`\\nas`), or WSL's list of distributions: Hold makes none.
    Shares {
        /// WSL's distributions rather than a server's shares.
        wsl: bool,
    },
}

/// Why a drop is refused. The drag picture says it, and the drop does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DropRefusal {
    /// A folder dropped into itself or into one of its own folders.
    IntoItself,
    /// Moved into the folder the items are already in: nothing would change.
    AlreadyThere,
    /// Into an archive Hold cannot write.
    ReadOnlyArchive,
    /// Into a list of search results.
    Results,
    /// Into a server's list of shares.
    Shares,
    /// Into WSL's list of distributions.
    Distributions,
    /// Nothing was dragged.
    Nothing,
}

impl DropRefusal {
    /// What the drag picture says; `None` where it says nothing, as Explorer does (the pointer
    /// alone shows the drop is refused).
    pub fn text(self) -> Option<&'static str> {
        match self {
            Self::IntoItself => Some("Un dossier ne va pas dans lui-même"),
            Self::ReadOnlyArchive => Some(messages::ARCHIVE_READ_ONLY),
            Self::Results => Some("Les résultats de recherche ne reçoivent pas de fichiers."),
            Self::Shares => Some(messages::SHARES_READ_ONLY),
            Self::Distributions => Some(messages::DISTRIBUTIONS_READ_ONLY),
            Self::AlreadyThere | Self::Nothing => None,
        }
    }
}

/// What a drop of `sources` onto `target` does, with `keys` held: where it goes and how, or why
/// it is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropPlan {
    /// The folder the items go into.
    pub dest: PathBuf,
    /// Copy, move or shortcuts.
    pub effect: DropEffect,
}

impl DropPlan {
    /// What the drag picture says: « Copier dans Projets ».
    pub fn label(&self) -> String {
        let verb = match self.effect {
            DropEffect::Copy => "Copier",
            DropEffect::Move => "Déplacer",
            DropEffect::Link => "Créer des raccourcis",
        };
        format!("{verb} dans {}", path::title(&self.dest))
    }
}

/// The effect of the keys and volumes alone (decision 21): Alt makes shortcuts, Ctrl copies,
/// Shift moves; else the same volume as the first item moves and another copies.
pub fn effect(sources: &[PathBuf], dest: &Path, keys: DropKeys) -> DropEffect {
    if keys.alt {
        return DropEffect::Link;
    }
    if keys.ctrl {
        return DropEffect::Copy;
    }
    if keys.shift {
        return DropEffect::Move;
    }
    let same_volume = sources
        .first()
        .and_then(|s| path::root(s))
        .zip(path::root(dest))
        .is_some_and(|(a, b)| path::same(&a, &b));
    if same_volume {
        DropEffect::Move
    } else {
        DropEffect::Copy
    }
}

/// What dropping `sources` onto `target` with `keys` held does, or why it is refused.
pub fn plan(
    sources: &[PathBuf],
    target: &DropTarget,
    keys: DropKeys,
) -> Result<DropPlan, DropRefusal> {
    if sources.is_empty() {
        return Err(DropRefusal::Nothing);
    }
    let (dest, effect) = match target {
        DropTarget::Results => return Err(DropRefusal::Results),
        DropTarget::Shares { wsl: false } => return Err(DropRefusal::Shares),
        DropTarget::Shares { wsl: true } => return Err(DropRefusal::Distributions),
        DropTarget::Archive {
            writable: false, ..
        } => return Err(DropRefusal::ReadOnlyArchive),
        // (into an archive a drop always copies, never moves: Partie 2 of the spec; no
        // shortcut inside an archive either)
        DropTarget::Archive {
            path,
            writable: true,
        } => (path.clone(), DropEffect::Copy),
        DropTarget::Folder(dest) => (dest.clone(), effect(sources, dest, keys)),
    };
    refusal(sources, &dest, effect).map_or(Ok(DropPlan { dest, effect }), Err)
}

/// Why dropping `sources` into `dest` as `effect` makes no sense, if it does not.
///
/// A folder never goes into itself or one of its own folders by a copy or a move. A move into
/// the folder the items are all in changes nothing. A copy there makes « x - Copie » beside them,
/// as in Explorer (rustyfiles issue 219), and a shortcut there is « x - Raccourci.lnk ». A shortcut
/// may go into the folder it points to, but not onto the folder itself.
pub fn refusal(sources: &[PathBuf], dest: &Path, effect: DropEffect) -> Option<DropRefusal> {
    let onto = |s: &PathBuf| path::same(s, dest);
    let inside = |s: &PathBuf| path::below(s, dest).is_some();
    match effect {
        DropEffect::Link if sources.iter().any(onto) => Some(DropRefusal::IntoItself),
        DropEffect::Link => None,
        _ if sources.iter().any(inside) => Some(DropRefusal::IntoItself),
        DropEffect::Move
            if sources
                .iter()
                .all(|s| path::parent(s).is_some_and(|p| path::same(&p, dest))) =>
        {
            Some(DropRefusal::AlreadyThere)
        }
        _ => None,
    }
}

/// What a drag out of Hold does next, each time Windows' drag loop asks (`QueryContinueDrag`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragNext {
    /// The button is still held: the drag goes on.
    Go,
    /// The button is up: the items are dropped where the pointer is.
    Drop,
    /// Échap: nothing is dropped (spec « Échap annule »).
    Cancel,
}

/// What the drag does next.
/// - `escape_said`: Windows' loop says Échap was pressed (it learns it by the keyboard's messages
///   of its own thread, which the drag's thread does not get while the page has the keyboard).
/// - `escape_held`: Échap is down now, whichever window has the keyboard.
/// - `button_held`: the left or the right button is still down.
pub fn drag_next(escape_said: bool, escape_held: bool, button_held: bool) -> DragNext {
    if escape_said || escape_held {
        DragNext::Cancel
    } else if button_held {
        DragNext::Go
    } else {
        DragNext::Drop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_cancels_the_drag_however_it_is_seen_and_a_released_button_drops() {
        // (the smoke's case: the page had the keyboard, Windows' loop never heard Échap)
        assert_eq!(drag_next(false, true, true), DragNext::Cancel);
        assert_eq!(drag_next(true, false, true), DragNext::Cancel);
        // (Échap wins over a button let go at the same moment: nothing is dropped)
        assert_eq!(drag_next(false, true, false), DragNext::Cancel);
        assert_eq!(drag_next(false, false, true), DragNext::Go);
        assert_eq!(drag_next(false, false, false), DragNext::Drop);
    }

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }
    const NONE: DropKeys = DropKeys {
        ctrl: false,
        shift: false,
        alt: false,
    };
    const CTRL: DropKeys = DropKeys {
        ctrl: true,
        shift: false,
        alt: false,
    };
    const SHIFT: DropKeys = DropKeys {
        ctrl: false,
        shift: true,
        alt: false,
    };
    const ALT: DropKeys = DropKeys {
        ctrl: false,
        shift: false,
        alt: true,
    };

    #[test]
    fn the_rule_is_explorers() {
        let src = vec![p(r"C:\a\x.txt")];
        assert_eq!(effect(&src, Path::new(r"C:\b"), NONE), DropEffect::Move);
        assert_eq!(effect(&src, Path::new(r"D:\b"), NONE), DropEffect::Copy);
        assert_eq!(effect(&src, Path::new(r"D:\b"), SHIFT), DropEffect::Move);
        assert_eq!(effect(&src, Path::new(r"C:\b"), CTRL), DropEffect::Copy);
        assert_eq!(effect(&src, Path::new(r"C:\b"), ALT), DropEffect::Link);
        assert_eq!(effect(&src, Path::new(r"D:\b"), ALT), DropEffect::Link);
        // Alt wins over Ctrl and Shift; Ctrl over Shift
        let all = DropKeys {
            ctrl: true,
            shift: true,
            alt: true,
        };
        assert_eq!(effect(&src, Path::new(r"C:\b"), all), DropEffect::Link);
        let both = DropKeys {
            ctrl: true,
            shift: true,
            alt: false,
        };
        assert_eq!(effect(&src, Path::new(r"C:\b"), both), DropEffect::Copy);
    }

    #[test]
    fn the_volume_is_compared_without_case_and_a_share_is_a_volume() {
        assert_eq!(
            effect(&[p(r"c:\a\x")], Path::new(r"C:\b"), NONE),
            DropEffect::Move
        );
        assert_eq!(
            effect(&[p(r"C:/a/x")], Path::new(r"C:\b"), NONE),
            DropEffect::Move
        );
        let share = vec![p(r"\\nas\photos\2024\a.jpg")];
        assert_eq!(
            effect(&share, Path::new(r"\\nas\photos\tri"), NONE),
            DropEffect::Move
        );
        assert_eq!(
            effect(&share, Path::new(r"\\NAS\Photos"), NONE),
            DropEffect::Move
        );
        assert_eq!(
            effect(&share, Path::new(r"\\nas\docs"), NONE),
            DropEffect::Copy
        );
        assert_eq!(effect(&share, Path::new(r"C:\b"), NONE), DropEffect::Copy);
        // a path that is not one (nothing to compare) copies: nothing is lost
        assert_eq!(
            effect(&[p("relative")], Path::new(r"C:\b"), NONE),
            DropEffect::Copy
        );
    }

    #[test]
    fn a_folder_never_goes_into_itself() {
        let a = vec![p(r"C:\a")];
        for keys in [NONE, CTRL, SHIFT] {
            let target = DropTarget::Folder(p(r"C:\a"));
            assert_eq!(
                plan(&a, &target, keys),
                Err(DropRefusal::IntoItself),
                "{keys:?}"
            );
            let target = DropTarget::Folder(p(r"C:\a\sub"));
            assert_eq!(
                plan(&a, &target, keys),
                Err(DropRefusal::IntoItself),
                "{keys:?}"
            );
            let target = DropTarget::Folder(p(r"c:\A\SUB\deeper"));
            assert_eq!(
                plan(&a, &target, keys),
                Err(DropRefusal::IntoItself),
                "case: {keys:?}"
            );
        }
        // a sibling whose name starts the same is another folder
        let target = DropTarget::Folder(p(r"C:\ab"));
        assert!(plan(&a, &target, NONE).is_ok());
        assert_eq!(
            DropRefusal::IntoItself.text(),
            Some("Un dossier ne va pas dans lui-même")
        );
    }

    #[test]
    fn a_move_into_its_own_folder_is_refused_and_a_copy_there_is_a_duplicate() {
        let src = vec![p(r"C:\a\x.txt"), p(r"C:\a\y.txt")];
        let here = DropTarget::Folder(p(r"C:\a"));
        assert_eq!(plan(&src, &here, NONE), Err(DropRefusal::AlreadyThere));
        assert_eq!(plan(&src, &here, SHIFT), Err(DropRefusal::AlreadyThere));
        assert_eq!(
            DropRefusal::AlreadyThere.text(),
            None,
            "the pointer alone says it"
        );
        // (rustyfiles issue 219: Ctrl and a drop in the same folder did nothing)
        assert_eq!(
            plan(&src, &here, CTRL).map(|p| p.effect),
            Ok(DropEffect::Copy)
        );
        assert_eq!(
            plan(&src, &here, ALT).map(|p| p.effect),
            Ok(DropEffect::Link)
        );
        // items from two folders: some do move
        let mixed = vec![p(r"C:\a\x.txt"), p(r"C:\b\y.txt")];
        assert_eq!(
            plan(&mixed, &here, NONE).map(|p| p.effect),
            Ok(DropEffect::Move)
        );
    }

    #[test]
    fn a_shortcut_may_go_into_the_folder_it_points_to_but_not_onto_it() {
        let a = vec![p(r"C:\a")];
        let into = DropTarget::Folder(p(r"C:\a\sub"));
        assert_eq!(plan(&a, &into, ALT).map(|p| p.effect), Ok(DropEffect::Link));
        let onto = DropTarget::Folder(p(r"C:\a"));
        assert_eq!(plan(&a, &onto, ALT), Err(DropRefusal::IntoItself));
    }

    #[test]
    fn an_archive_takes_copies_only_and_a_read_only_one_nothing() {
        let src = vec![p(r"C:\a\x.txt")];
        let zip = DropTarget::Archive {
            path: p(r"C:\a\photos.zip\2024"),
            writable: true,
        };
        for keys in [NONE, SHIFT, CTRL, ALT] {
            let got = plan(&src, &zip, keys).unwrap();
            assert_eq!(got.effect, DropEffect::Copy, "{keys:?}");
            assert_eq!(got.label(), "Copier dans 2024");
        }
        let locked = DropTarget::Archive {
            path: p(r"C:\a\photos.7z"),
            writable: false,
        };
        assert_eq!(plan(&src, &locked, NONE), Err(DropRefusal::ReadOnlyArchive));
        assert_eq!(
            DropRefusal::ReadOnlyArchive.text(),
            Some("Cette archive est en lecture seule.")
        );
    }

    #[test]
    fn results_and_an_empty_drag_take_nothing() {
        let src = vec![p(r"C:\a\x.txt")];
        assert_eq!(
            plan(&src, &DropTarget::Results, NONE),
            Err(DropRefusal::Results)
        );
        assert!(DropRefusal::Results.text().is_some());
        let target = DropTarget::Folder(p(r"D:\b"));
        assert_eq!(plan(&[], &target, NONE), Err(DropRefusal::Nothing));
        assert_eq!(DropRefusal::Nothing.text(), None);
        let shares = DropTarget::Shares { wsl: false };
        assert_eq!(plan(&src, &shares, NONE), Err(DropRefusal::Shares));
        let wsl = DropTarget::Shares { wsl: true };
        assert_eq!(plan(&src, &wsl, NONE), Err(DropRefusal::Distributions));
    }

    #[test]
    fn the_picture_says_what_the_drop_does_and_where() {
        let src = vec![p(r"C:\a\x.txt")];
        let to = |d: &str, keys| plan(&src, &DropTarget::Folder(p(d)), keys).unwrap().label();
        assert_eq!(to(r"D:\Projets", NONE), "Copier dans Projets");
        assert_eq!(to(r"C:\Projets", NONE), "Déplacer dans Projets");
        assert_eq!(to(r"C:\Projets", ALT), "Créer des raccourcis dans Projets");
        assert_eq!(to(r"D:\", NONE), "Copier dans D:");
    }
}
