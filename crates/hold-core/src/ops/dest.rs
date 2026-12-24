//! The destination typed in the Copy and Move windows: how it reads (as Ctrl L reads a path:
//! absolute, relative to the active pane's folder, UNC, `%NOM%`, `..`), what the window
//! refuses without touching the disk, and what a destination that does not exist means.

use std::path::{Path, PathBuf};

use super::names::{FORBIDDEN, is_reserved};
use super::request::{Mode, Source};
use crate::command;
use crate::path;

/// Why the window refuses the destination; it stays open, the sentence under the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DestRefusal {
    /// Nothing typed.
    Empty,
    /// A name of the path holds a forbidden character (or is a device name).
    Forbidden,
    /// A folder into itself or one of its subfolders: its name.
    IntoItself {
        /// The folder's name.
        name: String,
        /// Copy or move, for the verb.
        mode: Mode,
    },
    /// Moving to the folder the entries are in.
    MoveInPlace,
    /// A server alone, `\\nas`: the copies go into one of its shares. The server's name.
    Server(String),
}

impl DestRefusal {
    /// The sentence, word for word from the spec.
    pub fn text(&self) -> String {
        match self {
            DestRefusal::Empty => "Indiquez un dossier de destination.".to_string(),
            DestRefusal::Forbidden => {
                r#"Un nom ne peut pas contenir \ / : * ? " < > |"#.to_string()
            }
            DestRefusal::IntoItself { name, mode } => format!(
                "Impossible de {} « {name} » dans lui-même.",
                match mode {
                    Mode::Copy => "copier",
                    Mode::Move => "déplacer",
                }
            ),
            DestRefusal::Server(name) => {
                format!(r"Indiquez un dossier de ce serveur : \\{name}\partage.")
            }
            DestRefusal::MoveInPlace => "Ces éléments sont déjà dans ce dossier.".to_string(),
        }
    }
}

/// What the window's field means, once read and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dest {
    /// Copy or move to this path (a folder, or the new path of a single entry).
    To(PathBuf),
    /// F5 to the folder the entries are in: a copy in place, each under its free name.
    Duplicate,
}

/// Reads `typed` (its `%NOM%` already expanded) from `base`, the active pane's folder.
pub fn read(typed: &str, base: &Path) -> Result<PathBuf, DestRefusal> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(DestRefusal::Empty);
    }
    // the names under the root, as typed: a drive's `:` and the separators are not in them
    let body = typed
        .strip_prefix(r"\\")
        .or_else(|| typed.strip_prefix("//"))
        .unwrap_or_else(|| match typed.as_bytes() {
            [l, b':', ..] if l.is_ascii_alphabetic() => &typed[2..],
            _ => typed,
        });
    let bad = body
        .split(['\\', '/'])
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .any(|n| n.chars().any(|c| FORBIDDEN.contains(&c) || c.is_control()) || is_reserved(n));
    if bad {
        return Err(DestRefusal::Forbidden);
    }
    command::resolve(base, typed).ok_or(DestRefusal::Forbidden)
}

/// Checks the destination `dest` against `sources`.
pub fn place(dest: PathBuf, sources: &[Source], mode: Mode) -> Result<Dest, DestRefusal> {
    not_a_server(&dest)?;
    if let Some(s) = sources.iter().find(|s| s.is_dir && inside(&dest, &s.path)) {
        return Err(DestRefusal::IntoItself {
            name: s.name.clone(),
            mode,
        });
    }
    if !sources.is_empty() && sources.iter().all(|s| is_in(&s.path, &dest)) {
        return match mode {
            Mode::Copy => Ok(Dest::Duplicate),
            Mode::Move => Err(DestRefusal::MoveInPlace),
        };
    }
    Ok(Dest::To(dest))
}

/// Refuses a server alone, whose folders are its shares.
pub fn not_a_server(dest: &Path) -> Result<(), DestRefusal> {
    path::server(dest).map_or(Ok(()), |server| Err(DestRefusal::Server(server)))
}

/// Whether `path` is directly in `folder`, without case.
pub fn is_in(path: &Path, folder: &Path) -> bool {
    path::parent(path).is_some_and(|up| path::same(&up, folder))
}

/// Whether `path` is `folder` or under it, without case.
pub fn inside(path: &Path, folder: &Path) -> bool {
    let mut at = Some(path.to_path_buf());
    while let Some(p) = at {
        if path::same(&p, folder) {
            return true;
        }
        at = path::parent(&p);
    }
    false
}

/// What the engine finds on the disk at the destination, just before it copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// A folder.
    Folder,
    /// A file: for a single entry, the copy's new path (and a conflict); see [`target`].
    File,
    /// Nothing; `parent` tells whether its folder exists.
    Nothing {
        /// The folder above exists.
        parent: bool,
    },
}

/// Where the copies go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The folder they go into.
    pub folder: PathBuf,
    /// The new name of a single entry's copy.
    pub name: Option<String>,
    /// The folder is to be made first (with the ones above it that are missing).
    pub create: bool,
}

/// The rule of a destination as Total Commander reads it (spec, decision 5): an existing
/// folder takes the copies; for a single entry, a path that does not exist but whose folder
/// does is the copy's new name (`D:\x\neuf.txt`), and so is a file there (the copy then
/// meets it as a conflict); otherwise the missing folders are made and the copies go in.
pub fn target(dest: &Path, single: bool, found: Found) -> Target {
    let as_name = |create| Target {
        folder: path::parent(dest).unwrap_or_else(|| dest.to_path_buf()),
        name: path::file_name(dest).map(str::to_string),
        create,
    };
    match found {
        Found::Folder => Target {
            folder: dest.to_path_buf(),
            name: None,
            create: false,
        },
        Found::File if single => as_name(false),
        Found::Nothing { parent: true } if single => as_name(false),
        Found::File | Found::Nothing { .. } => Target {
            folder: dest.to_path_buf(),
            name: None,
            create: true,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_alone_takes_no_copy() {
        let refused = copy(r"\\nas\").unwrap_err();
        assert_eq!(refused, DestRefusal::Server("nas".into()));
        assert_eq!(
            refused.text(),
            r"Indiquez un dossier de ce serveur : \\nas\partage."
        );
    }

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn src(name: &str, is_dir: bool) -> Vec<Source> {
        vec![Source::new(Path::new(r"D:\Projets"), name, is_dir)]
    }

    fn placed(
        typed: &str,
        base: &Path,
        sources: &[Source],
        mode: Mode,
    ) -> Result<Dest, DestRefusal> {
        place(read(typed, base)?, sources, mode)
    }

    fn copy(typed: &str) -> Result<Dest, DestRefusal> {
        placed(
            typed,
            Path::new(r"D:\Projets"),
            &src("rapport.pdf", false),
            Mode::Copy,
        )
    }

    #[test]
    fn dest_absolute_relative_unc_vars_dotdot() {
        assert_eq!(copy(r"E:\Sauvegarde\"), Ok(Dest::To(p(r"E:\Sauvegarde"))));
        assert_eq!(copy(r"e:/sauvegarde"), Ok(Dest::To(p(r"E:\sauvegarde"))));
        assert_eq!(copy("archives"), Ok(Dest::To(p(r"D:\Projets\archives"))));
        assert_eq!(copy(r"..\Autre"), Ok(Dest::To(p(r"D:\Autre"))));
        assert_eq!(copy(r"\Racine"), Ok(Dest::To(p(r"D:\Racine"))));
        assert_eq!(
            copy(r"\\nas\partage\x"),
            Ok(Dest::To(p(r"\\nas\partage\x")))
        );
        // `%NOM%` is expanded by the caller before: the text read here is the path
        assert_eq!(
            copy(r"C:\Users\moi\AppData\Roaming"),
            Ok(Dest::To(p(r"C:\Users\moi\AppData\Roaming")))
        );
    }

    #[test]
    fn refusals_with_spec_texts() {
        assert_eq!(copy("  "), Err(DestRefusal::Empty));
        assert_eq!(
            DestRefusal::Empty.text(),
            "Indiquez un dossier de destination."
        );
        for bad in [r"E:\a*b", r"E:\x\a?", r"x\a<b", r"E:\a:b", r"E:\x\CON"] {
            assert_eq!(copy(bad), Err(DestRefusal::Forbidden), "{bad}");
        }
        let into =
            |typed: &str, mode| placed(typed, Path::new(r"D:\Projets"), &src("src", true), mode);
        assert_eq!(
            into(r"D:\Projets\src", Mode::Copy).unwrap_err().text(),
            "Impossible de copier « src » dans lui-même."
        );
        assert_eq!(
            into(r"src\sous\dossier", Mode::Move).unwrap_err().text(),
            "Impossible de déplacer « src » dans lui-même."
        );
        assert_eq!(
            into(r"d:\PROJETS\SRC", Mode::Copy).map_err(|e| e.text()),
            Err("Impossible de copier « src » dans lui-même.".to_string()),
            "without case"
        );
        assert!(into(r"D:\Projets\src2", Mode::Copy).is_ok(), "a sibling");
        assert_eq!(
            into(r"D:\Projets", Mode::Move).unwrap_err().text(),
            "Ces éléments sont déjà dans ce dossier."
        );
    }

    #[test]
    fn copy_to_same_folder_is_duplicate() {
        assert_eq!(copy(r"D:\Projets\"), Ok(Dest::Duplicate));
        assert_eq!(copy("."), Ok(Dest::Duplicate));
        assert_eq!(copy(r"d:\projets"), Ok(Dest::Duplicate));
    }

    #[test]
    fn missing_dest_one_item_is_new_name() {
        let t = target(
            Path::new(r"D:\x\neuf.txt"),
            true,
            Found::Nothing { parent: true },
        );
        assert_eq!(
            t,
            Target {
                folder: p(r"D:\x"),
                name: Some("neuf.txt".into()),
                create: false
            }
        );
        // a folder that exists takes the copy under its own name
        let t = target(Path::new(r"D:\x"), true, Found::Folder);
        assert_eq!((t.folder, t.name, t.create), (p(r"D:\x"), None, false));
        // its folder missing too: the folders are made, the copy goes in
        let t = target(
            Path::new(r"D:\x\y\z"),
            true,
            Found::Nothing { parent: false },
        );
        assert_eq!((t.folder, t.name, t.create), (p(r"D:\x\y\z"), None, true));
    }

    #[test]
    fn missing_dest_many_creates_folders() {
        let t = target(
            Path::new(r"D:\x\neuf"),
            false,
            Found::Nothing { parent: true },
        );
        assert_eq!(
            t,
            Target {
                folder: p(r"D:\x\neuf"),
                name: None,
                create: true
            }
        );
    }
}
