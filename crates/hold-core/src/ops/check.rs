//! What is checked of an operation before it starts, whoever asks for it: a window of Hold, or an
//! agent. Texts and paths only: what is on the disk is the engine's to look at. A refusal is the
//! sentence the person reads under the window's field, or the agent in its answer.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::dest::{self, Dest};
use super::flat_copy::FromFlat;
use super::names::NameRefusal;
use super::pack::{self, PackFormat};
use super::request::{Member, Mode, OnConflict, Source, Work};
use crate::messages;
use crate::path;
use crate::settings::PackLevel;

/// Refuses sources given twice, or inside one another: what is done to one would be done to the
/// other. `real` is where each really is, whatever the way it was given by. The windows do not ask
/// it: their sources are entries of a list, each once, and results of a search may well be one in
/// the other.
pub fn sources_ok(sources: &[Source], real: &[PathBuf]) -> Result<(), String> {
    let mut given: HashMap<String, &Source> = HashMap::with_capacity(sources.len());
    for (s, real) in sources.iter().zip(real) {
        let Some(other) = given.insert(path::key(real), s) else {
            continue;
        };
        return Err(match path::same(&other.path, &s.path) {
            true => format!("{} est donné deux fois.", quoted(&s.path)),
            false => format!(
                "{} et {} sont le même élément.",
                quoted(&other.path),
                quoted(&s.path)
            ),
        });
    }
    for (s, real) in sources.iter().zip(real) {
        let mut above = path::parent(real);
        while let Some(at) = above {
            if let Some(other) = given.get(&path::key(&at)) {
                return Err(format!(
                    "{} est dans {}, donné aussi : donnez l'un ou l'autre.",
                    quoted(&s.path),
                    quoted(&other.path)
                ));
            }
            above = path::parent(&at);
        }
    }
    Ok(())
}

/// The copy or the move of `sources` to the folder `dest`. A copy to the folder they are in makes
/// copies beside them.
pub fn transfer(
    sources: Vec<Source>,
    dest: PathBuf,
    mode: Mode,
    on_conflict: OnConflict,
) -> Result<Work, String> {
    match dest::place(dest, &sources, mode).map_err(|e| e.text())? {
        Dest::Duplicate => Ok(Work::Duplicate {
            sources,
            name: None,
        }),
        Dest::To(dest) => Ok(Work::Transfer {
            mode,
            sources,
            dest,
            folder: true,
            on_conflict,
            answers: Vec::new(),
            asked: Vec::new(),
            flat: None,
        }),
    }
}

/// [`transfer`] of files of the flat view `from` to the folder `dest`: with « Garder les
/// sous-dossiers », each in its own subfolder there. To the folder the flat view started from,
/// that is where each already is: a copy goes beside it, a move is refused.
pub fn from_flat(
    sources: Vec<Source>,
    dest: PathBuf,
    mode: Mode,
    on_conflict: OnConflict,
    from: FromFlat,
) -> Result<Work, String> {
    // (the list names them by their whole path)
    let sources: Vec<Source> = (sources.into_iter())
        .map(|s| Source {
            name: path::file_name(&s.path).unwrap_or(&s.name).to_string(),
            ..s
        })
        .collect();
    let mut work = if !from.keep {
        transfer(sources, dest, mode, on_conflict)?
    } else {
        dest::not_a_server(&dest).map_err(|e| e.text())?;
        if path::same(&from.root, &dest) {
            return match mode {
                Mode::Copy => Ok(Work::Duplicate {
                    sources,
                    name: None,
                }),
                Mode::Move => Err(dest::DestRefusal::MoveInPlace.text()),
            };
        }
        Work::Transfer {
            mode,
            sources,
            dest,
            folder: true,
            on_conflict,
            answers: Vec::new(),
            asked: Vec::new(),
            flat: None,
        }
    };
    // (one file sent as it is goes as from a folder: the field may give it a new name)
    if let Work::Transfer { flat, sources, .. } = &mut work
        && (from.keep || sources.len() > 1)
    {
        *flat = Some(from);
    }
    Ok(work)
}

/// The copy to the folder `dest` of `members`, all in the folder `base` of `archive`.
pub fn extract(
    archive: PathBuf,
    members: Vec<Member>,
    base: String,
    dest: PathBuf,
    on_conflict: OnConflict,
) -> Result<Work, String> {
    dest::not_a_server(&dest).map_err(|e| e.text())?;
    if path::below(&archive, &dest).is_some() {
        return Err(messages::ARCHIVE_NOT_INTO_ITSELF.to_string());
    }
    Ok(Work::Extract {
        archive,
        members,
        base,
        dest,
        folder: true,
        on_conflict,
        answers: Vec::new(),
        asked: Vec::new(),
    })
}

/// The new archive `dest` of `sources`. With `delete_after`, they go to the bin once it is made,
/// unless it is in one of them: it would go too.
pub fn compress(
    sources: Vec<Source>,
    dest: PathBuf,
    format: PackFormat,
    level: PackLevel,
    delete_after: bool,
) -> Result<Work, String> {
    dest::not_a_server(&dest).map_err(|e| e.text())?;
    if path::parent(&dest).is_none() {
        // (`\\nas\x.zip`: among the shares, not in one)
        let server = path::up(&dest).and_then(|up| path::server(&up));
        return Err(server.map_or(NameRefusal::Empty.text(), |server| {
            dest::DestRefusal::Server(server).text()
        }));
    }
    let inside = |s: &Source| path::below(&s.path, &dest).is_some();
    Ok(Work::Compress {
        delete_after: delete_after && !sources.iter().any(inside),
        sources,
        dest,
        format,
        level,
    })
}

/// The extraction of all of `archives` to the folder `dest`; a set in several parts counts once.
pub fn unpack(archives: &[Source], dest: PathBuf, on_conflict: OnConflict) -> Result<Work, String> {
    dest::not_a_server(&dest).map_err(|e| e.text())?;
    if archives
        .iter()
        .any(|a| path::below(&a.path, &dest).is_some())
    {
        return Err(messages::ARCHIVE_NOT_INTO_ITSELF.to_string());
    }
    Ok(Work::Unpack {
        archives: pack::paths_of_each(archives),
        dest,
        on_conflict,
        answers: Vec::new(),
        asked: Vec::new(),
    })
}

/// `path` as a refusal names it. (`hold-mcp` finds the paths of a message by these quotes.)
pub fn quoted(path: &Path) -> String {
    format!("« {} »", path.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(all: &[(&str, bool)]) -> Vec<Source> {
        let of = |(path, is_dir): &(&str, bool)| {
            let path = Path::new(path);
            let dir = path::parent(path).unwrap();
            Source::new(&dir, path::file_name(path).unwrap(), *is_dir)
        };
        all.iter().map(of).collect()
    }

    fn to(all: &[(&str, bool)], dest: &str, mode: Mode) -> Result<Work, String> {
        transfer(sources(all), dest.into(), mode, OnConflict::Skip)
    }

    /// [`sources_ok`] of sources that are where they say.
    fn ok(sources: &[Source]) -> Result<(), String> {
        let real: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
        sources_ok(sources, &real)
    }

    #[test]
    fn a_source_given_twice_is_refused() {
        let twice = [(r"D:\x\a", true), (r"D:\y\b", false), (r"d:\X\A", true)];
        assert_eq!(
            ok(&sources(&twice)).unwrap_err(),
            r"« D:\X\A » est donné deux fois."
        );
        assert_eq!(ok(&sources(&twice[..2])), Ok(()));
    }

    /// By where they are, and named as they were given.
    #[test]
    fn two_ways_to_one_source_are_refused() {
        let real = |all: &[&str]| all.iter().map(PathBuf::from).collect::<Vec<_>>();
        let two = sources(&[(r"D:\x\a", true), (r"S:\a", true)]);
        assert_eq!(
            sources_ok(&two, &real(&[r"D:\x\a", r"D:\X\a"])).unwrap_err(),
            r"« D:\x\a » et « S:\a » sont le même élément."
        );
        assert_eq!(
            sources_ok(&two, &real(&[r"D:\x\a", r"D:\x\A\b"])).unwrap_err(),
            r"« S:\a » est dans « D:\x\a », donné aussi : donnez l'un ou l'autre."
        );
        assert_eq!(sources_ok(&two, &real(&[r"D:\x\a", r"D:\y\a"])), Ok(()));
    }

    #[test]
    fn a_source_in_another_is_refused() {
        for order in [[0, 1], [1, 0]] {
            let both = [(r"D:\x\a\sous\b.txt", false), (r"D:\X\a", true)];
            let both = order.map(|i| both[i]);
            assert_eq!(
                ok(&sources(&both)).unwrap_err(),
                r"« D:\x\a\sous\b.txt » est dans « D:\X\a », donné aussi : donnez l'un ou l'autre."
            );
        }
        // (a name that begins like another is another)
        let beside = [(r"D:\x\a", true), (r"D:\x\ab", true)];
        assert_eq!(ok(&sources(&beside)), Ok(()));
    }

    #[test]
    fn a_folder_into_itself_is_refused_as_in_the_window() {
        for dest in [r"D:\x\a", r"d:\x\A\sous"] {
            for (mode, verb) in [(Mode::Copy, "copier"), (Mode::Move, "déplacer")] {
                assert_eq!(
                    to(&[(r"D:\x\b.txt", false), (r"D:\x\a", true)], dest, mode),
                    Err(format!("Impossible de {verb} « a » dans lui-même."))
                );
            }
        }
    }

    #[test]
    fn the_folder_the_sources_are_in() {
        let two = [(r"D:\x\a", true), (r"D:\x\b.txt", false)];
        assert_eq!(
            to(&two, r"D:\X", Mode::Move),
            Err("Ces éléments sont déjà dans ce dossier.".into())
        );
        assert_eq!(
            to(&two, r"D:\X", Mode::Copy),
            Ok(Work::Duplicate {
                sources: sources(&two),
                name: None,
            })
        );
    }

    #[test]
    fn a_copy_goes_to_a_folder_only() {
        assert_eq!(
            to(&[(r"D:\x\b.txt", false)], r"E:\y", Mode::Copy),
            Ok(Work::Transfer {
                mode: Mode::Copy,
                sources: sources(&[(r"D:\x\b.txt", false)]),
                dest: r"E:\y".into(),
                folder: true,
                on_conflict: OnConflict::Skip,
                answers: Vec::new(),
                asked: Vec::new(),
                flat: None,
            })
        );
        let server = to(&[(r"D:\x\b.txt", false)], r"\\nas", Mode::Copy);
        assert!(server.unwrap_err().contains(r"\\nas\partage"));
    }

    #[test]
    fn nothing_is_written_in_an_archive_read() {
        let zip = sources(&[(r"D:\x\a.zip", false)]);
        let into = |dest: &str| unpack(&zip, dest.into(), OnConflict::Ask);
        // (true of every archive, one Hold changes or not: decision 224)
        let itself = Err(messages::ARCHIVE_NOT_INTO_ITSELF.into());
        assert_eq!(into(r"D:\x\A.zip\b"), itself);
        assert!(into(r"D:\x").is_ok());
        let out = |dest: &str| {
            let (base, rule) = (String::new(), OnConflict::Ask);
            extract(r"D:\x\a.zip".into(), Vec::new(), base, dest.into(), rule)
        };
        assert_eq!(out(r"D:\x\a.zip"), itself);
        assert!(out(r"D:\x").is_ok());
    }

    #[test]
    fn the_sources_stay_when_the_archive_is_in_one() {
        let made = |dest: &str| {
            let sources = sources(&[(r"D:\x\a", true)]);
            compress(
                sources,
                dest.into(),
                PackFormat::Zip,
                PackLevel::Normal,
                true,
            )
        };
        let deletes = |dest: &str| match made(dest) {
            Ok(Work::Compress { delete_after, .. }) => delete_after,
            other => panic!("{other:?}"),
        };
        assert!(deletes(r"D:\x\a.zip"));
        assert!(!deletes(r"D:\x\a\b.zip"));
        assert!(made(r"\\nas\a.zip").unwrap_err().contains(r"\\nas\partage"));
    }
}
