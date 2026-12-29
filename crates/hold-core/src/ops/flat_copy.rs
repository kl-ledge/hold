//! What F5 and F6 make of the files of a flat view (Ctrl B; spec
//! `2026-12-26-hold-vue-a-plat-design.md`, « Copier ou déplacer »): where each goes, with
//! « Garder les sous-dossiers » checked or not, and the parts the engine carries one after the
//! other, so that two files of one name ask the usual question.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::messages;
use super::request::{Mode, OnConflict, Source};
use crate::path;

/// The flat view the sources of a copy or a move come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FromFlat {
    /// The folder it started from.
    pub root: PathBuf,
    /// « Garder les sous-dossiers »: each file goes to its own subfolder, made again under the
    /// destination. Without it, all go to one folder.
    pub keep: bool,
}

impl FromFlat {
    /// The folder of `source` under the one the flat view started from: `2025\Énergie`; `""` for
    /// a file right in it.
    pub fn subfolder(&self, source: &Path) -> String {
        path::parent(source)
            .and_then(|up| path::below(&self.root, &up))
            .unwrap_or_default()
            .replace('/', "\\")
    }

    /// The folder `source` goes into, the destination being `dest`.
    pub fn folder(&self, dest: &Path, source: &Path) -> PathBuf {
        if !self.keep {
            return dest.to_path_buf();
        }
        // (one name at a time: a server's path has its own separator)
        (self.subfolder(source).split('\\'))
            .filter(|name| !name.is_empty())
            .fold(dest.to_path_buf(), |at, name| path::join(&at, name))
    }

    /// The copy as the engine carries it: parts one after the other, each into its folder. No
    /// part has a name twice: the second file of a name comes once the first is there, and asks
    /// the usual question. (In one part, it would go beside it without a word.)
    pub fn parts(&self, sources: &[Source], dest: &Path) -> Vec<FlatPart> {
        let mut parts: Vec<(usize, PathBuf, Vec<Source>)> = Vec::new();
        let mut at: HashMap<(String, usize), usize> = HashMap::new();
        let mut times: HashMap<String, usize> = HashMap::new();
        // (to a folder of the flat view itself, the place of a file can be that of another one still
        // to go: that one goes first, or it would be replaced and the wrong file go on in its turn)
        let mut sources: Vec<&Source> = sources.iter().collect();
        if path::below(&self.root, dest).is_some() {
            match self.keep {
                true => sources
                    .sort_by_key(|s| std::cmp::Reverse(path::key(&s.path).matches('\\').count())),
                false => sources.sort_by_key(|s| {
                    !path::parent(&s.path).is_some_and(|up| path::same(&up, dest))
                }),
            }
        }
        for source in sources {
            let folder = self.folder(dest, &source.path);
            let time = times
                .entry(path::key(&path::join(&folder, &source.name)))
                .or_default();
            let nth = *time;
            *time += 1;
            let i = *at.entry((path::key(&folder), nth)).or_insert_with(|| {
                parts.push((nth, folder, Vec::new()));
                parts.len() - 1
            });
            parts[i].2.push(source.clone());
        }
        parts.sort_by_key(|(nth, ..)| *nth);
        (parts.into_iter())
            .map(|(nth, folder, sources)| FlatPart {
                folder,
                sources,
                again: nth > 0,
            })
            .collect()
    }
}

/// A part of the copy of a flat view's files ([`FromFlat::parts`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatPart {
    /// Its folder.
    pub folder: PathBuf,
    /// Its files, no two of one name.
    pub sources: Vec<Source>,
    /// A part before it took their names there.
    pub again: bool,
}

impl FlatPart {
    /// Its rule when a file exists: « remplacer » chosen beforehand is for what was there before
    /// the copy, never for the file of that name it has just brought (moved, it would be lost):
    /// that one is kept beside. Any other rule stands: « demander » asks.
    pub fn rule(&self, chosen: OnConflict) -> OnConflict {
        match chosen {
            OnConflict::Replace if self.again => OnConflict::KeepBoth,
            rule => rule,
        }
    }
}

/// How many files the window names, at most: the snapshot carries them.
pub const SHOWN: usize = 100;

/// What the Copy or Move window opened from a flat view adds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatCopyView {
    /// « Garder les sous-dossiers » is checked: never when the window opens.
    pub keep: bool,
    /// The line under it: which subfolders it makes again.
    pub help: String,
    /// The files, at most [`SHOWN`].
    pub files: Vec<FlatFile>,
    /// The line after them when there are more: `et 1 148 autres fichiers`.
    pub more: Option<String>,
    /// `Deux fichiers s'appellent « contrat-energie.pdf » : …`, when all go to one folder and
    /// « Si un fichier existe » says « demander »; `None` without two of one name.
    pub twins: Option<String>,
    /// The line at the bottom otherwise.
    pub undo: String,
}

impl FlatCopyView {
    /// The window opened for `sources`, of the flat view started from `root`: unchecked.
    pub fn new(mode: Mode, root: &Path, sources: &[Source]) -> Self {
        let from = FromFlat {
            root: root.to_path_buf(),
            keep: false,
        };
        let name = |s: &Source| path::file_name(&s.path).unwrap_or(&s.name).to_string();
        let mut two: Vec<String> = Vec::new();
        let mut names: HashMap<String, usize> = HashMap::new();
        for s in sources {
            *names.entry(name(s).to_lowercase()).or_default() += 1;
            if two.len() < 2 {
                let folder = from.subfolder(&s.path);
                if !folder.is_empty() && !two.contains(&folder) {
                    two.push(folder);
                }
            }
        }
        let twin = (sources.iter().map(name)).find_map(|n| {
            Some(names[&n.to_lowercase()])
                .filter(|k| *k > 1)
                .map(|k| (n, k))
        });
        Self {
            keep: false,
            help: messages::keep_help(&two),
            files: (sources.iter().take(SHOWN))
                .map(|s| FlatFile {
                    name: name(s),
                    folder: from.subfolder(&s.path),
                })
                .collect(),
            more: (sources.len() > SHOWN).then(|| messages::more_files(sources.len() - SHOWN)),
            twins: twin.map(|(name, n)| messages::twins(&name, n)),
            undo: messages::flat_undo(mode).to_string(),
        }
    }
}

/// A file of the window's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatFile {
    /// Its name.
    pub name: String,
    /// Its subfolder, `2025\Énergie`; `""` for one right in the folder.
    pub folder: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(all: &[&str]) -> Vec<Source> {
        (all.iter())
            .map(|p| {
                let p = Path::new(p);
                Source::new(
                    &path::parent(p).unwrap(),
                    path::file_name(p).unwrap(),
                    false,
                )
            })
            .collect()
    }

    fn parts(keep: bool, all: &[&str], dest: &str) -> Vec<(String, Vec<String>)> {
        let from = FromFlat {
            root: PathBuf::from(r"D:\Factures"),
            keep,
        };
        (from.parts(&sources(all), Path::new(dest)).into_iter())
            .map(
                |FlatPart {
                     folder, sources, ..
                 }| {
                    let some = sources
                        .iter()
                        .map(|s| s.path.to_string_lossy().into_owned());
                    (folder.to_string_lossy().into_owned(), some.collect())
                },
            )
            .collect()
    }

    const THREE: [&str; 4] = [
        r"D:\Factures\2025\Énergie\contrat.pdf",
        r"D:\Factures\2026\Garanties\Contrat.pdf",
        r"D:\Factures\2026\Garanties\lave-linge.pdf",
        r"D:\Factures\a.txt",
    ];

    fn part(folder: &str, files: &[&str]) -> (String, Vec<String>) {
        (
            folder.to_string(),
            files.iter().map(ToString::to_string).collect(),
        )
    }

    #[test]
    fn unchecked_all_go_to_one_folder_and_the_second_of_a_name_comes_after() {
        assert_eq!(
            parts(false, &THREE, r"E:\x"),
            [
                part(r"E:\x", &[THREE[0], THREE[2], THREE[3]]),
                part(r"E:\x", &[THREE[1]]),
            ]
        );
    }

    /// « Remplacer » is for the files there before: not for the one just moved there.
    #[test]
    fn a_file_the_copy_has_just_brought_is_never_replaced_beforehand() {
        let from = FromFlat {
            root: PathBuf::from(r"D:\Factures"),
            keep: false,
        };
        let parts = from.parts(&sources(&THREE), Path::new(r"E:\x"));
        let rules = |chosen| parts.iter().map(|p| p.rule(chosen)).collect::<Vec<_>>();
        assert_eq!(
            rules(OnConflict::Replace),
            [OnConflict::Replace, OnConflict::KeepBoth]
        );
        for same in [OnConflict::Ask, OnConflict::Skip, OnConflict::ReplaceSame] {
            assert_eq!(rules(same), [same, same]);
        }
    }

    /// To a folder of the view itself: a file whose place another would take goes before it.
    #[test]
    fn a_file_in_the_way_of_another_goes_first() {
        let list = sources(&[r"D:\F\f.txt", r"D:\F\z\f.txt"]);
        let order = |keep| {
            let from = FromFlat {
                root: PathBuf::from(r"D:\F"),
                keep,
            };
            (from.parts(&list, Path::new(r"D:\F\z")).into_iter())
                .flat_map(|p| p.sources.into_iter().map(move |s| (s.path, p.again)))
                .collect::<Vec<_>>()
        };
        let (top, below) = (PathBuf::from(r"D:\F\f.txt"), PathBuf::from(r"D:\F\z\f.txt"));
        assert_eq!(order(true), [(below.clone(), false), (top.clone(), false)]);
        assert_eq!(order(false), [(below, false), (top, true)]);
    }

    #[test]
    fn checked_each_goes_to_its_subfolder() {
        assert_eq!(
            parts(true, &THREE, r"E:\x"),
            [
                part(r"E:\x\2025\Énergie", &[THREE[0]]),
                part(r"E:\x\2026\Garanties", &[THREE[1], THREE[2]]),
                part(r"E:\x", &[THREE[3]]),
            ]
        );
    }

    #[test]
    fn a_server_s_folder_and_a_drive_s_root() {
        assert_eq!(
            parts(true, &THREE[..1], "<sftp c1>/srv")[0].0,
            "<sftp c1>/srv/2025/Énergie"
        );
        assert_eq!(parts(true, &THREE[..1], r"E:\")[0].0, r"E:\2025\Énergie");
        let from = FromFlat {
            root: PathBuf::from(r"D:\"),
            keep: true,
        };
        assert_eq!(from.subfolder(Path::new(r"D:\a\b.txt")), "a");
        assert_eq!(from.subfolder(Path::new(r"D:\b.txt")), "");
    }
}
