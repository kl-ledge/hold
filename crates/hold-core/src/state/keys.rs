//! Paramètres › Raccourcis clavier (lot 6, PR 9): a key changed, a line or all of them back
//! to the scheme's, the scheme changed, the keys exported and imported. Each change is
//! saved at once, acts at once in the files window (the snapshot's `keymap`), and the bottom
//! line says it with Annuler, which puts the scheme and the changes back as they were.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::settings::{LastChange, SettingChange, SettingsFile};
use super::{Core, Effects};
use crate::keymap::{
    self, Action, CATALOG, CatalogLine, ImportPreview, KeyCategory, KeyResolve, KeyScheme, KeyTry,
    Parametric, shown,
};

/// The scheme and the changes as they were: what Annuler puts back after a change of keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeymapState {
    /// `keyScheme`.
    pub scheme: KeyScheme,
    /// `keymap`, as written.
    pub keymap: Value,
}

/// An action that lost a combination to a change, with what it has left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyLoser {
    /// The action.
    pub action: Action,
    /// Its line's label (« Historique des dossiers »).
    pub label: String,
    /// Its keys left, as Hold writes them: empty, « n'a plus de touche ».
    pub left: Vec<String>,
}

/// What a change of keys did, for the bottom line (the view writes the sentence).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum KeyDone {
    /// A free combination given, or one taken away: « Copier : Ctrl Maj C. », « Copier : non
    /// attribué. »
    Set {
        /// The line's action.
        action: Action,
        /// Its label.
        label: String,
        /// The combination given, as Hold writes it (`Ctrl 1…9` for a block); `None`: one
        /// taken away.
        keys: Option<String>,
        /// The line's keys now, as Hold writes them (empty: « non attribué »).
        now: Vec<String>,
    },
    /// « Prendre la touche »: « Alt ↓ va à Favoris ; Historique des dossiers n'a plus de
    /// touche. »
    Taken {
        /// The action that got it.
        action: Action,
        /// Its label.
        label: String,
        /// The combination, as Hold writes it.
        keys: String,
        /// Those that lost it.
        from: Vec<KeyLoser>,
    },
    /// « Échanger »: « Favoris et Historique des dossiers ont échangé leurs touches. »
    Swapped {
        /// The action changed.
        action: Action,
        /// Its label.
        label: String,
        /// The other one.
        other: Action,
        /// Its label.
        other_label: String,
    },
    /// A line's Rétablir: « Copier : touches par défaut. »
    Reset {
        /// The line's action.
        action: Action,
        /// Its label.
        label: String,
        /// Those that lost one of its keys, given back.
        from: Vec<KeyLoser>,
    },
    /// « Tout rétablir »: « Raccourcis rétablis : 2 changements effacés. »
    ResetAll {
        /// The changes gone.
        changes: usize,
    },
    /// « Schéma : Explorateur. »
    Scheme {
        /// The scheme now.
        scheme: KeyScheme,
        /// The changes kept (0 when they were given up).
        kept: usize,
        /// How many keys of the scheme the changes kept took.
        displaced: usize,
    },
    /// « Retirer ces entrées » (the amber banner): what `keymap` held that this Hold did not
    /// understand, gone from `settings.json`.
    Dropped {
        /// The banner's notes gone with them.
        count: usize,
    },
    /// « Importé : 5 changements, dont 2 nouveaux. »
    Imported {
        /// The file's changes.
        changes: usize,
        /// Those that were not the user's.
        new: usize,
    },
    /// « Exporté dans D:\Sauvegardes\hold-raccourcis.json : schéma Hold et 2 changements. »
    /// (« …, sans changement. » at 0). Not undone.
    Exported {
        /// The file, as Windows writes it.
        path: String,
        /// The scheme exported.
        scheme: KeyScheme,
        /// The changes exported.
        changes: usize,
    },
    /// « Impossible d'enregistrer dans … : <raison de Windows>. »
    ExportFailed {
        /// The file.
        path: String,
        /// Windows' reason.
        reason: String,
    },
}

/// A combination cell of a line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyCell {
    /// The action the cell's key does: the line's, or the second key's on a line of two
    /// (« Page précédente / suivante »). What `keymap_try` and `keymap_set` take.
    pub action: Action,
    /// Which of the action's combinations: 0 or 1.
    pub slot: u8,
    /// The combination in the table's form; for a block, its first (`Alt+Digit1`); `None`:
    /// « Non attribué ».
    pub keys: Option<String>,
    /// As Hold writes it (`Ctrl Maj C`, `Alt 1…9`, `Ctrl Alt lettre`).
    pub shown: Option<String>,
}

/// A line of Paramètres › Raccourcis clavier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyRow {
    /// The line's action (`keymap_reset` takes it).
    pub action: Action,
    /// Its label.
    pub label: String,
    /// Its category.
    pub category: KeyCategory,
    /// « Pas encore dans Hold »: greyed, its keys reserved, not changed.
    pub not_yet: bool,
    /// Not the scheme's keys: the coral dot, Rétablir active.
    pub changed: bool,
    /// Keys changed as a block, by their modifier.
    pub parametric: Option<Parametric>,
    /// « Raccourci » and « Autre combinaison »; one cell for a block.
    pub cells: Vec<KeyCell>,
}

/// A category's pill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyCategoryView {
    /// The category.
    pub id: KeyCategory,
    /// Its title.
    pub label: String,
    /// Its lines.
    pub count: usize,
    /// Its lines not in Hold yet (« 6 actions de cette catégorie ne sont pas encore dans
    /// Hold… »).
    pub not_yet: usize,
}

/// An action whose keys the two schemes give differently: « Passer au schéma Explorateur ? »
/// says what the scheme changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemeDiffRow {
    /// The action.
    pub action: Action,
    /// Its label.
    pub label: String,
    /// Its keys in Hold, as Hold writes them.
    pub hold: Vec<String>,
    /// Its keys in Explorateur.
    pub explorer: Vec<String>,
}

/// A change a file holds, for the import's preview: see [`keymap::ImportChange`].
pub type ImportChangeView = keymap::ImportChange;

/// The import's preview (`Importer`), from `keymap_preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum KeymapPreview {
    /// The file is being read.
    Reading {
        /// The file.
        path: String,
    },
    /// It could not be read.
    Unreadable {
        /// The file.
        path: String,
        /// Windows' reason.
        reason: String,
    },
    /// « Ce fichier n'est pas un fichier de raccourcis de Hold. »
    NotKeymap {
        /// The file.
        path: String,
    },
    /// Total Commander's `wincmd.ini`: recognised, not imported; Hold does not read it.
    TotalCommander {
        /// The file.
        path: String,
    },
    /// A keys file.
    Ready {
        /// The file.
        path: String,
        /// Its scheme.
        scheme: KeyScheme,
        /// Written by a newer Hold: « Ce fichier vient d'une version plus récente de Hold :
        /// 2 entrées ignorées. » (the count is `ignored`'s).
        newer: bool,
        /// Its changes by line.
        changes: Vec<ImportChangeView>,
        /// How many of them are new (0: « Rien de nouveau : ces 2 changements sont déjà les
        /// vôtres. », Importer greyed).
        new: usize,
        /// The keys they take from other actions (in amber).
        taken: Vec<keymap::ImportTaken>,
        /// What is left out (« action inconnue de cette version, touche invalide »).
        ignored: Vec<keymap::ImportIgnored>,
    },
}

/// Paramètres › Raccourcis clavier, in the snapshot while the Settings window is open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeysView {
    /// The scheme.
    pub scheme: KeyScheme,
    /// The lines changed: « + 2 changements ».
    pub changes: usize,
    /// The categories, in order, with their counts.
    pub categories: Vec<KeyCategoryView>,
    /// The lines, in order.
    pub rows: Vec<KeyRow>,
    /// What the schemes give differently.
    pub scheme_diff: Vec<SchemeDiffRow>,
    /// The import's preview, from the last `keymap_preview` (`None` before one).
    pub preview: Option<KeymapPreview>,
}

/// A keys file to write or read, off the window's thread and the state's lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeymapFileJob {
    /// « Exporter… »: `text` written to `path`; the answer comes back through
    /// [`Core::on_keymap_written`].
    Write {
        /// The file.
        path: PathBuf,
        /// Its text.
        text: String,
    },
    /// « Importer… »: `path` read (4 MiB at most); the answer comes back through
    /// [`Core::on_keymap_read`] with `seq` and `import`.
    Read {
        /// The file.
        path: PathBuf,
        /// Given back with the answer: a later read wins.
        seq: u64,
        /// Imported once read (`keymap_import`); else previewed.
        import: bool,
    },
}

/// Why a file could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFault {
    /// Windows' error code, when there is one: its message is Windows'.
    pub code: Option<u32>,
    /// The error as Rust says it, without a code.
    pub text: String,
}

/// The most of a keys file read: a bigger file is not one.
pub const KEYMAP_FILE_MAX: u64 = 4 * 1024 * 1024;

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn losers(taken: Vec<(Action, Vec<String>)>) -> Vec<KeyLoser> {
    taken
        .into_iter()
        .map(|(action, left)| KeyLoser {
            action,
            label: action.label().to_string(),
            left: left.iter().map(|k| shown(k)).collect(),
        })
        .collect()
}

impl Core {
    fn scheme(&self) -> KeyScheme {
        self.prefs.key_scheme
    }

    /// The scheme and the changes now.
    pub(crate) fn keymap_state(&self) -> KeymapState {
        KeymapState {
            scheme: self.scheme(),
            keymap: self.keymap_overrides.clone(),
        }
    }

    /// Puts a scheme and changes in place: the table follows at once.
    pub(crate) fn set_keymap_state(&mut self, state: KeymapState) -> KeymapState {
        let before = self.keymap_state();
        self.prefs.key_scheme = state.scheme;
        self.set_keymap(state.keymap);
        before
    }

    /// The lines changed now.
    fn key_changes(&self) -> usize {
        keymap::changed_lines(self.scheme(), &self.keymap_overrides).len()
    }

    /// Records a change of keys for the bottom line, with `before` for Annuler.
    fn key_done(&mut self, done: KeyDone, before: Option<KeymapState>) {
        let s = &mut self.settings_state;
        s.seq += 1;
        let undoable = before.is_some();
        // (the export is not undone: what was before it no longer is either, the line moved)
        s.undo = before.map(SettingChange::Keymap);
        s.last = Some(LastChange {
            change: SettingChange::Key(done),
            seq: s.seq,
            undoable,
            undone: false,
        });
    }

    /// What `keys` (as the view read it, `Ctrl+Shift+C`) given to `action`'s combination
    /// `slot` would do: free, taken (by whom, « Échanger » offered or not), or refused and
    /// why. Nothing changes.
    pub fn keymap_try(&self, action: Action, slot: u8, keys: &str) -> KeyTry {
        keymap::try_key(
            self.scheme(),
            &self.keymap_overrides,
            action,
            usize::from(slot),
            keys,
        )
    }

    /// Gives `keys` to `action`'s combination `slot` (`None`: takes it away, Retour arrière),
    /// a block for `Alt 1…9` and `Ctrl Alt lettre`; other actions that have it lose it
    /// (`Take`) or the one other gets the old combination (`Swap`). Saved at once, acting at
    /// once. A key refused, or `Swap` not offered, changes nothing.
    pub fn keymap_set(
        &mut self,
        action: Action,
        slot: u8,
        keys: Option<String>,
        resolve: KeyResolve,
    ) -> Effects {
        let before = self.keymap_state();
        let Ok(set) = keymap::set_key(
            before.scheme,
            &before.keymap,
            action,
            usize::from(slot),
            keys.as_deref(),
            resolve,
        ) else {
            return Effects::default();
        };
        if set.overrides == before.keymap {
            return Effects::default();
        }
        self.set_keymap(set.overrides);
        let line = CatalogLine::of(action);
        let label = action.label().to_string();
        let param = line.and_then(CatalogLine::parametric);
        let given = set.keys.as_deref().map(|k| match param {
            Some(p) => keymap::block_shown(p, k),
            None => shown(k),
        });
        let done = match (set.swapped, set.taken.is_empty(), given) {
            (Some(other), _, _) => KeyDone::Swapped {
                action,
                label,
                other,
                other_label: other.label().to_string(),
            },
            (None, false, Some(keys)) => KeyDone::Taken {
                action,
                label,
                keys,
                from: losers(set.taken),
            },
            (None, _, keys) => KeyDone::Set {
                action,
                label,
                keys,
                now: line.map(|l| self.line_shown(l)).unwrap_or_default(),
            },
        };
        self.key_done(done, Some(before));
        Effects::default()
    }

    /// A line back to its scheme's keys (`Some`), or every change gone, the scheme kept
    /// (`None`, « Tout rétablir », without a dialog). Nothing to undo changes nothing.
    pub fn keymap_reset(&mut self, action: Option<Action>) -> Effects {
        let before = self.keymap_state();
        let (overrides, done) = match action {
            Some(action) => {
                let (overrides, taken) = keymap::reset_line(before.scheme, &before.keymap, action);
                let line = CatalogLine::of(action).map_or(action, |l| l.action);
                (
                    overrides,
                    KeyDone::Reset {
                        action: line,
                        label: line.label().to_string(),
                        from: losers(taken),
                    },
                )
            }
            None => (
                keymap::drop_changes(&before.keymap),
                KeyDone::ResetAll {
                    changes: self.key_changes(),
                },
            ),
        };
        if overrides == before.keymap || matches!(done, KeyDone::ResetAll { changes: 0 }) {
            return Effects::default();
        }
        self.set_keymap(overrides);
        self.key_done(done, Some(before));
        Effects::default()
    }

    /// « Retirer ces entrées » (spec l. 65): the entries of `keymap`, and the keys of an entry,
    /// this Hold did not understand ([`keymap::drop_unread`]) taken out of `settings.json`,
    /// the rest kept as written; the banner's notes go with them, Annuler puts them back. A
    /// file that no longer reads, or that Hold does not keep (a newer Hold's), and nothing to
    /// take out, change nothing.
    pub fn keymap_drop_unread(&mut self) -> Effects {
        if matches!(
            self.settings_state.file,
            SettingsFile::Broken { .. } | SettingsFile::NotKept
        ) {
            return Effects::default();
        }
        let before = self.keymap_state();
        let overrides = keymap::drop_unread(&before.keymap);
        if overrides == before.keymap {
            return Effects::default();
        }
        // (the banner's count: the entries not understood, each note once; they are what
        // goes. A Quitter entry that loses a key changes its Alt F4 note's text: not counted)
        let mut gone: Vec<&String> = self
            .settings_state
            .keymap_notes
            .iter()
            .filter(|n| {
                n.reason.is_some_and(|r| {
                    !matches!(r, keymap::Skip::QuitGetsAltF4 | keymap::Skip::UnknownScheme)
                })
            })
            .map(|n| &n.text)
            .collect();
        gone.sort();
        gone.dedup();
        let count = gone.len();
        self.set_keymap(overrides);
        self.key_done(KeyDone::Dropped { count }, Some(before));
        Effects::default()
    }

    /// The scheme chosen: the changes kept win over it (`keep`, « Les garder »), or go (« Les
    /// abandonner »). The same scheme changes nothing.
    pub fn keymap_scheme(&mut self, scheme: KeyScheme, keep: bool) -> Effects {
        let before = self.keymap_state();
        if scheme == before.scheme {
            return Effects::default();
        }
        let (overrides, displaced) = keymap::scheme_switch(scheme, &before.keymap, keep);
        self.set_keymap_state(KeymapState {
            scheme,
            keymap: overrides,
        });
        let kept = self.key_changes();
        self.key_done(
            KeyDone::Scheme {
                scheme,
                kept: if keep { kept } else { 0 },
                displaced,
            },
            Some(before),
        );
        Effects::default()
    }

    /// « Exporter… »: the scheme and the changes written to `path` off the window's thread;
    /// the bottom line says it then.
    pub fn keymap_export(&mut self, path: PathBuf) -> Effects {
        let text = keymap::export_text(
            self.scheme(),
            &self.keymap_overrides,
            env!("CARGO_PKG_VERSION"),
        );
        let mut fx = Effects::default();
        fx.keymap_files.push(KeymapFileJob::Write { path, text });
        fx
    }

    /// The export written, or not.
    pub fn on_keymap_written(&mut self, path: &Path, result: Result<(), FileFault>) {
        let done = match result {
            Ok(()) => KeyDone::Exported {
                path: path_text(path),
                scheme: self.scheme(),
                changes: self.key_changes(),
            },
            Err(fault) => KeyDone::ExportFailed {
                path: path_text(path),
                reason: self.fault_text(&fault),
            },
        };
        self.key_done(done, None);
    }

    fn fault_text(&self, fault: &FileFault) -> String {
        match fault.code {
            Some(code) => (self.env.os_message)(code),
            None => fault.text.clone(),
        }
    }

    fn read_keymap_file(&mut self, path: PathBuf, import: bool) -> Effects {
        let s = &mut self.settings_state;
        s.keymap_read += 1;
        let seq = s.keymap_read;
        if !import {
            s.keymap_preview = Some(KeymapPreview::Reading {
                path: path_text(&path),
            });
        }
        let mut fx = Effects::default();
        fx.keymap_files
            .push(KeymapFileJob::Read { path, seq, import });
        fx
    }

    /// « Importer… » with `path` chosen: read off the window's thread, then its preview.
    pub fn keymap_preview(&mut self, path: PathBuf) -> Effects {
        self.read_keymap_file(path, false)
    }

    /// « Importer » in the preview: `path` read again, and its scheme and changes take the
    /// place of the user's. A file that is not a keys file changes nothing (the preview says
    /// why).
    pub fn keymap_import(&mut self, path: PathBuf) -> Effects {
        self.read_keymap_file(path, true)
    }

    /// A keys file read (`bytes`), or not; a late answer (another read asked since) is
    /// dropped.
    pub fn on_keymap_read(
        &mut self,
        seq: u64,
        path: &Path,
        import: bool,
        result: Result<Vec<u8>, FileFault>,
    ) -> Effects {
        if seq != self.settings_state.keymap_read {
            return Effects::default();
        }
        let text = path_text(path);
        let bytes = match result {
            Ok(bytes) => bytes,
            Err(fault) => {
                let reason = self.fault_text(&fault);
                self.settings_state.keymap_preview =
                    Some(KeymapPreview::Unreadable { path: text, reason });
                return Effects::default();
            }
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        let preview = keymap::preview_import(
            name.as_deref().unwrap_or_default(),
            &bytes,
            self.scheme(),
            &self.keymap_overrides,
        );
        let (view, imported) = match preview {
            ImportPreview::NotKeymap => (KeymapPreview::NotKeymap { path: text }, None),
            ImportPreview::TotalCommander => (KeymapPreview::TotalCommander { path: text }, None),
            ImportPreview::Ready {
                scheme,
                keymap,
                newer,
                changes,
                taken,
                ignored,
            } => {
                let new = changes.iter().filter(|c| c.new).count();
                let counts = (changes.len(), new);
                (
                    KeymapPreview::Ready {
                        path: text,
                        scheme,
                        newer,
                        changes,
                        new,
                        taken,
                        ignored,
                    },
                    Some((KeymapState { scheme, keymap }, counts)),
                )
            }
        };
        match (import, imported) {
            (true, Some((state, (changes, new)))) => {
                let before = self.set_keymap_state(state);
                self.settings_state.keymap_preview = None;
                self.key_done(KeyDone::Imported { changes, new }, Some(before));
            }
            _ => self.settings_state.keymap_preview = Some(view),
        }
        Effects::default()
    }

    /// A line's keys now, as Hold writes them.
    fn line_shown(&self, line: &CatalogLine) -> Vec<String> {
        self.key_row(
            line,
            &keymap::keys_by_action(self.scheme(), &self.keymap_overrides),
        )
        .cells
        .iter()
        .filter_map(|c| c.shown.clone())
        .collect()
    }

    fn key_row(&self, line: &CatalogLine, now: &[(Action, Vec<String>)]) -> KeyRow {
        let keys = |a: Action| -> Vec<String> {
            now.iter()
                .find(|(b, _)| *b == a)
                .map(|(_, k)| k.clone())
                .unwrap_or_default()
        };
        let cell = |action: Action, slot: u8| {
            let k = keys(action).get(usize::from(slot)).cloned();
            KeyCell {
                action,
                slot,
                shown: k.as_deref().map(shown),
                keys: k,
            }
        };
        let param = line.parametric();
        let cells = match (param, line.second) {
            (Some(p), _) => {
                let first = keys(line.action).first().cloned();
                vec![KeyCell {
                    action: line.action,
                    slot: 0,
                    shown: first.as_deref().map(|k| keymap::block_shown(p, k)),
                    keys: first,
                }]
            }
            (None, Some(second)) => vec![cell(line.action, 0), cell(second, 0)],
            (None, None) => vec![cell(line.action, 0), cell(line.action, 1)],
        };
        KeyRow {
            action: line.action,
            label: line.label.to_string(),
            category: line.category,
            not_yet: line.not_yet(),
            changed: false,
            parametric: param,
            cells,
        }
    }

    /// Paramètres › Raccourcis clavier, while the Settings window is open.
    pub(crate) fn keys_view(&self) -> KeysView {
        let scheme = self.scheme();
        let now = keymap::keys_by_action(scheme, &self.keymap_overrides);
        let changed = keymap::changed_lines(scheme, &self.keymap_overrides);
        let rows: Vec<KeyRow> = CATALOG
            .iter()
            .map(|line| KeyRow {
                changed: changed.iter().any(|c| std::ptr::eq(*c, line)),
                ..self.key_row(line, &now)
            })
            .collect();
        KeysView {
            scheme,
            changes: changed.len(),
            categories: KeyCategory::ALL
                .iter()
                .map(|&id| KeyCategoryView {
                    id,
                    label: id.label().to_string(),
                    count: CATALOG.iter().filter(|l| l.category == id).count(),
                    not_yet: CATALOG
                        .iter()
                        .filter(|l| l.category == id && l.not_yet())
                        .count(),
                })
                .collect(),
            rows,
            scheme_diff: keymap::scheme_diff()
                .into_iter()
                .map(|(action, hold, explorer)| SchemeDiffRow {
                    action,
                    label: action.label().to_string(),
                    hold: hold.iter().map(|k| shown(k)).collect(),
                    explorer: explorer.iter().map(|k| shown(k)).collect(),
                })
                .collect(),
            preview: self.settings_state.keymap_preview.clone(),
        }
    }

    /// How many lines are changed, for the section's counter (« 2 modifiés »).
    pub(crate) fn keys_not_default(&self) -> usize {
        self.key_changes()
    }
}
