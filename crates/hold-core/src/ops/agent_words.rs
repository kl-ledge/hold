//! The French words of the agents' operations in the « Agents » panel (mockup `docs/mockups/agents`):
//! a title with a verb, since they are not only copies, and under it where things are, how much was
//! done or why it is not undone. A long name is cut in its middle, a long path to its two ends; the
//! whole text goes with it, for the tooltip. Names an agent may have chosen are written as they are
//! ([`plain::shown`]).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::messages::{counted, items};
use super::request::{ArchiveEdit, Done, LeftOut, Mode, Source, Work};
use crate::format::size_fr;
use crate::messages::count_fr;
use crate::path;
use crate::plain;

/// The longest name written whole; past it, what stays of its start and of its end.
const NAME: usize = 44;
const NAME_ENDS: (usize, usize) = (24, 19);
/// The longest path written whole.
const PATH: usize = 36;

/// A text as the panel writes it, and whole for its tooltip.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    /// Its long names and paths cut.
    pub text: String,
    /// Nothing cut.
    pub tip: String,
}

impl Said {
    /// What is written the same in both.
    pub fn plain(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            tip: text.clone(),
            text,
        }
    }

    /// `make`, once with what is cut, once with what is whole.
    fn both(make: impl Fn(bool) -> String) -> Self {
        Self {
            text: make(false),
            tip: make(true),
        }
    }

    /// `self`, ` · ` and `other`; one alone when the other is empty.
    #[must_use]
    pub fn and(self, other: Said) -> Self {
        let join = |a: String, b: String| match (a.is_empty(), b.is_empty()) {
            (true, _) => b,
            (_, true) => a,
            _ => format!("{a} · {b}"),
        };
        Self {
            text: join(self.text, other.text),
            tip: join(self.tip, other.tip),
        }
    }
}

/// What an operation does, for the panel to tell without reading its words: a permanent deletion
/// is drawn apart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentOpKind {
    /// « Copier ».
    Copy,
    /// « Déplacer ».
    Move,
    /// « Dupliquer ».
    Duplicate,
    /// « Mettre à la corbeille ».
    Recycle,
    /// « Supprimer définitivement ».
    DeletePermanently,
    /// « Renommer ».
    Rename,
    /// « Créer le dossier ».
    NewFolder,
    /// « Créer le fichier ».
    NewFile,
    /// « Créer 2 raccourcis », or links of another kind (Ctrl Maj F5).
    Link,
    /// « Extraire », from one archive or several, or one of its members opened.
    Extract,
    /// « Compresser ».
    Compress,
    /// « Tester » archives.
    Check,
    /// « Annuler »: the undo of another operation. The default only for `AgentWords`'s `Default`,
    /// never published: every operation's words come from [`AgentWords::of`] or
    /// [`AgentWords::undo`].
    #[default]
    Undo,
}

impl AgentOpKind {
    /// What `work` does.
    pub fn of(work: &Work) -> Self {
        match work {
            Work::Transfer {
                mode: Mode::Copy, ..
            }
            | Work::Resume {
                mode: Mode::Copy, ..
            } => Self::Copy,
            Work::Transfer {
                mode: Mode::Move, ..
            }
            | Work::Resume {
                mode: Mode::Move, ..
            } => Self::Move,
            Work::Duplicate { .. } => Self::Duplicate,
            Work::Recycle { .. } => Self::Recycle,
            Work::Delete { .. } => Self::DeletePermanently,
            // (a multiple renaming is a renaming for the panel: it destroys nothing)
            Work::Rename { .. } | Work::MultiRename { .. } => Self::Rename,
            Work::NewFolder { .. } => Self::NewFolder,
            // (a person's only: the closest words, should one reach the panel)
            Work::NewFile { .. } | Work::Paste { .. } => Self::NewFile,
            Work::CreateLinks { .. } => Self::Link,
            Work::Extract { .. } | Work::Unpack { .. } | Work::OpenMember { .. } => Self::Extract,
            // (a person's only: what it is closest to)
            Work::Receive { .. } | Work::ReceiveToEdit { .. } | Work::SendBack { .. } => Self::Copy,
            Work::Compress { .. } => Self::Compress,
            Work::Check { .. } => Self::Check,
            // (a person's only: what it does to the archive, a deletion drawn apart)
            Work::EditArchive { edit, .. } => match edit {
                ArchiveEdit::Add { .. } => Self::Copy,
                ArchiveEdit::NewFolder { .. } => Self::NewFolder,
                ArchiveEdit::Rename { .. } => Self::Rename,
                ArchiveEdit::Delete { .. } => Self::DeletePermanently,
            },
            // (« Synchroniser » of « Comparer les dossiers »: copies both ways; its recycle bin, with
            // « Asymétrique » only, sends nothing away for good)
            Work::Sync { .. } => Self::Copy,
            Work::Steps(_) => Self::Undo,
        }
    }
}

/// What the panel says of an operation, made once from its work: the panel is drawn many times a
/// second, and an operation may have 10 000 items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentWords {
    /// What it does.
    pub kind: AgentOpKind,
    /// `Déplacer 12 fichiers → D:\Factures`.
    pub title: Said,
    /// The verb and what it acts on, without where: `Déplacer 12 fichiers`.
    pub action: Said,
    /// The folder it acts in or takes from; `None` when that is several.
    pub from: Option<PathBuf>,
    /// The folder it puts things in, when that is another.
    pub to: Option<PathBuf>,
    /// `depuis C:\Scans`, `dans D:\Factures`.
    pub place: Said,
    /// Once undone: `les 12 fichiers sont revenus dans C:\Scans`.
    pub undone: Said,
    /// `ne s’annule pas : partage sans corbeille`; empty when it can be undone, or needs no reason.
    pub no_undo: String,
    /// What its questions say of it, after the agent's name: `copie 12 fichiers vers E:\Sauvegarde`.
    pub asks: Said,
}

impl AgentWords {
    /// The words of `work`, which can be undone or not where it acts.
    pub fn of(work: &Work, undoable: bool) -> Self {
        Self {
            kind: AgentOpKind::of(work),
            title: Said::both(|whole| title(work, undoable, whole)),
            action: Said::both(|whole| action(work, whole)),
            from: from(work),
            to: to(work),
            place: Said::both(|whole| place(work, whole)),
            undone: Said::both(|whole| undone(work, whole)),
            no_undo: match undoable {
                true => String::new(),
                false => no_undo(work),
            },
            asks: Said::both(|whole| asks(work, whole)),
        }
    }

    /// The words of the undo of the operation that has these.
    #[must_use]
    pub fn undo(&self) -> Self {
        let title = |t: &str| format!("Annuler : {t}");
        Self {
            kind: AgentOpKind::Undo,
            title: Said {
                text: title(&self.title.text),
                tip: title(&self.title.tip),
            },
            action: Said {
                text: title(&self.action.text),
                tip: title(&self.action.tip),
            },
            from: self.from.clone(),
            to: self.to.clone(),
            asks: Said::plain("annule une opération"),
            ..Self::default()
        }
    }
}

fn cut(name: &str) -> String {
    let all: Vec<char> = name.chars().collect();
    if all.len() <= NAME {
        return name.to_string();
    }
    let start: String = all[..NAME_ENDS.0].iter().collect();
    let end: String = all[all.len() - NAME_ENDS.1..].iter().collect();
    format!("{}…{}", start.trim_end(), end.trim_start())
}

/// A name in a title: between « » when it has a space.
fn name(name: &str, whole: bool) -> String {
    let shown = plain::shown(name);
    in_title(if whole { shown } else { cut(&shown) })
}

/// A name already written as it is shown, in a title.
fn in_title(shown: String) -> String {
    let drawn = plain::in_order(&shown);
    match shown.contains(' ') {
        true => format!("« {drawn} »"),
        false => drawn,
    }
}

/// The question of a permanent deletion, nothing cut: `Supprimer définitivement le dossier 2019`.
pub fn deletion(sources: &[Source]) -> String {
    let named = |one: &Source| in_title(plain::exact(&one.name));
    format!("Supprimer définitivement {}", deleted(sources, named))
}

/// `scan.pdf`, `le dossier 2019`, `3 dossiers`, `102 éléments`.
fn deleted(sources: &[Source], named: impl Fn(&Source) -> String) -> String {
    match sources {
        [one] if one.is_dir => format!("le dossier {}", named(one)),
        [one] => named(one),
        all if all.iter().all(|s| s.is_dir) => counted(all.len(), "dossier", "dossiers"),
        all => items(all.len()),
    }
}

/// The path of a folder: `D:\Projets\…\Comptes rendus`, or `C:\…\Téléchargements` when that is
/// still long.
pub(crate) fn folder(at: &Path, whole: bool) -> String {
    plain::in_order(&folder_in_words(at, whole))
}

fn folder_in_words(at: &Path, whole: bool) -> String {
    let text = plain::shown(&at.to_string_lossy());
    if whole || text.chars().count() <= PATH {
        return text;
    }
    let Some(root) = path::root(at) else {
        return cut(&text);
    };
    let mut names = Vec::new();
    let mut up = at.to_path_buf();
    while let (Some(parent), Some(name)) = (path::parent(&up), path::file_name(&up)) {
        names.push(plain::shown(name));
        up = parent;
    }
    let root = plain::shown(&root.to_string_lossy());
    let root = root.trim_end_matches('\\');
    let (Some(last), Some(first)) = (names.first(), names.last()) else {
        return text;
    };
    let last = cut(last);
    let short = match names.len() {
        1 => return format!("{root}\\{last}"),
        2 => format!("{root}\\{first}\\{last}"),
        _ => format!("{root}\\{first}\\…\\{last}"),
    };
    match short.chars().count() <= PATH {
        true => short,
        false => format!("{root}\\…\\{last}"),
    }
}

fn name_at(at: &Path, whole: bool) -> String {
    match path::file_name(at) {
        Some(n) => name(n, whole),
        None => folder(at, whole),
    }
}

/// The noun of what is acted on, in the singular and the plural.
fn noun(all_dirs: bool, all_files: bool) -> (&'static str, &'static str) {
    match (all_dirs, all_files) {
        (true, _) => ("dossier", "dossiers"),
        (_, true) => ("fichier", "fichiers"),
        _ => ("élément", "éléments"),
    }
}

fn noun_of(sources: &[Source]) -> (&'static str, &'static str) {
    noun(
        sources.iter().all(|s| s.is_dir),
        sources.iter().all(|s| !s.is_dir),
    )
}

/// `scan.pdf`, `12 fichiers`.
fn what(sources: &[Source], whole: bool) -> String {
    match sources {
        [one] => name(&one.name, whole),
        _ => {
            let (one, many) = noun_of(sources);
            counted(sources.len(), one, many)
        }
    }
}

/// `scan.pdf`, `3 éléments`, whatever they are.
fn some_items(sources: &[Source], whole: bool) -> String {
    match sources {
        [one] => name(&one.name, whole),
        _ => items(sources.len()),
    }
}

fn archives(all: &[PathBuf], whole: bool) -> String {
    match all {
        [one] => name_at(one, whole),
        _ => counted(all.len(), "archive", "archives"),
    }
}

fn members(work: &Work, whole: bool) -> String {
    match work {
        Work::Extract { members, .. } => match members.as_slice() {
            [one] => name(one.name(), whole),
            _ => {
                let dirs = members.iter().all(|m| m.is_dir);
                let (one, many) = noun(dirs, members.iter().all(|m| !m.is_dir));
                counted(members.len(), one, many)
            }
        },
        _ => String::new(),
    }
}

fn title(work: &Work, undoable: bool, whole: bool) -> String {
    match work {
        Work::Transfer {
            mode,
            sources,
            dest,
            ..
        }
        | Work::Resume {
            mode,
            sources,
            dest,
            ..
        } => {
            let verb = match mode {
                Mode::Copy => "Copier",
                Mode::Move => "Déplacer",
            };
            format!("{verb} {} → {}", what(sources, whole), folder(dest, whole))
        }
        Work::Duplicate { sources, .. } => format!("Dupliquer {}", what(sources, whole)),
        Work::Recycle { sources } => {
            format!("Mettre {} à la corbeille", some_items(sources, whole))
        }
        Work::Delete { sources, .. } => {
            let named = |one: &Source| name(&one.name, whole);
            format!("Supprimer définitivement {}", deleted(sources, named))
        }
        Work::Rename { from, to } => {
            format!("Renommer {} → {}", name_at(from, whole), name_at(to, whole))
        }
        Work::Sync {
            left,
            right,
            copies,
            ..
        } => {
            let back = (copies.iter())
                .any(|c| path::same(&c.dest, left) || path::below(left, &c.dest).is_some());
            let arrow = if back { "↔" } else { "→" };
            format!(
                "Synchroniser {} {arrow} {}",
                folder(left, whole),
                folder(right, whole)
            )
        }
        Work::MultiRename { dir, names } => {
            format!(
                "Renommer {} dans {}",
                items(names.len()),
                folder(dir, whole)
            )
        }
        Work::CreateLinks { kind, dest, links } => {
            let made = crate::links::button(*kind, links.len());
            format!("{made} dans {}", folder(dest, whole))
        }
        Work::NewFolder { path } | Work::NewFile { path } | Work::Paste { path, .. } => {
            let kind = match work {
                Work::NewFolder { .. } => "dossier",
                _ => "fichier",
            };
            let made = path::file_name(path).unwrap_or_default();
            let made = plain::shown(made);
            let made = plain::in_order(&if whole { made } else { cut(&made) });
            // (the line under it says why it is not undone, and no longer where it is)
            match path::parent(path).filter(|_| !undoable) {
                Some(at) => format!("Créer le {kind} {made} → {}", folder(&at, whole)),
                None => format!("Créer le {kind} {made}"),
            }
        }
        Work::Extract { dest, .. } => {
            format!(
                "Extraire {} → {}",
                members(work, whole),
                folder(dest, whole)
            )
        }
        Work::Unpack {
            archives: all,
            dest,
            ..
        } => format!(
            "Extraire {} → {}",
            archives(all, whole),
            folder(dest, whole)
        ),
        Work::Compress { sources, dest, .. } => {
            let to = match undoable {
                true => name_at(dest, whole),
                false => folder(dest, whole),
            };
            format!("Compresser {} → {to}", what(sources, whole))
        }
        Work::OpenMember { member, .. } => format!("Extraire {}", name(member.name(), whole)),
        Work::Receive { file, .. } | Work::ReceiveToEdit { file, .. } => {
            format!("Recevoir {}", name_at(file, whole))
        }
        Work::SendBack { file, .. } => format!("Renvoyer {}", name_at(file, whole)),
        Work::Check { archives: all } => format!("Tester {}", archives(all, whole)),
        Work::EditArchive { archive, .. } => format!("Mise à jour de {}", name_at(archive, whole)),
        Work::Steps(_) => "Annuler".to_string(),
    }
}

/// What an operation does, without where: `Déplacer 12 fichiers`, `Renommer scan.pdf en
/// facture-12.pdf`, `Compresser photos-noel en .zip`.
fn action(work: &Work, whole: bool) -> String {
    match work {
        Work::Transfer { mode, sources, .. } | Work::Resume { mode, sources, .. } => {
            let verb = match mode {
                Mode::Copy => "Copier",
                Mode::Move => "Déplacer",
            };
            format!("{verb} {}", what(sources, whole))
        }
        Work::Rename { from, to } => {
            format!(
                "Renommer {} en {}",
                name_at(from, whole),
                name_at(to, whole)
            )
        }
        Work::NewFolder { path } | Work::NewFile { path } | Work::Paste { path, .. } => {
            let kind = match work {
                Work::NewFolder { .. } => "dossier",
                _ => "fichier",
            };
            let made = path::file_name(path).unwrap_or_default();
            let made = plain::shown(made);
            let made = plain::in_order(&if whole { made } else { cut(&made) });
            format!("Créer le {kind} {made}")
        }
        Work::Extract { .. } => format!("Extraire {}", members(work, whole)),
        Work::Unpack { archives: all, .. } => format!("Extraire {}", archives(all, whole)),
        Work::Compress { sources, dest, .. } => match extension(dest) {
            Some(ext) => format!("Compresser {} en .{ext}", what(sources, whole)),
            None => format!("Compresser {}", what(sources, whole)),
        },
        // (its folder is the line's place: `Renommer 6 éléments`)
        Work::MultiRename { names, .. } => format!("Renommer {}", items(names.len())),
        // (`Créer 2 raccourcis`, the folder is the line's place)
        Work::CreateLinks { kind, links, .. } => crate::links::button(*kind, links.len()),
        Work::Duplicate { .. }
        | Work::Recycle { .. }
        | Work::Delete { .. }
        | Work::OpenMember { .. }
        | Work::Receive { .. }
        | Work::ReceiveToEdit { .. }
        | Work::SendBack { .. }
        | Work::Check { .. }
        | Work::Sync { .. }
        | Work::EditArchive { .. }
        | Work::Steps(_) => title(work, true, whole),
    }
}

/// The extension of an archive, `tar.gz` included: `zip`, `7z`.
fn extension(archive: &Path) -> Option<String> {
    let name = plain::shown(path::file_name(archive)?);
    let lower = name.to_lowercase();
    let start = ["tar.gz", "tar.bz2", "tar.xz", "tar.zst"]
        .iter()
        .find(|ext| lower.ends_with(&format!(".{ext}")))
        .map_or_else(
            || name.rfind('.').map(|i| i + 1),
            |ext| Some(name.len() - ext.len()),
        )?;
    let ext = &name[start..];
    (start > 1 && !ext.is_empty()).then(|| ext.to_string())
}

/// The one folder `paths` are in; `None` when they are in several.
fn one_folder<'a>(paths: impl Iterator<Item = &'a PathBuf>) -> Option<PathBuf> {
    match folders(paths).as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

/// The folder an operation acts in or takes from.
fn from(work: &Work) -> Option<PathBuf> {
    let of = |sources: &[Source]| one_folder(sources.iter().map(|s| &s.path));
    match work {
        Work::Transfer { sources, .. }
        | Work::Resume { sources, .. }
        | Work::Duplicate { sources, .. }
        | Work::Recycle { sources }
        | Work::Delete { sources, .. }
        | Work::Compress { sources, .. } => of(sources),
        Work::Extract { archive, .. }
        | Work::OpenMember { archive, .. }
        | Work::EditArchive { archive, .. } => path::parent(archive),
        Work::Receive { file, .. }
        | Work::ReceiveToEdit { file, .. }
        | Work::SendBack { file, .. } => path::parent(file),
        Work::Unpack { archives, .. } | Work::Check { archives } => one_folder(archives.iter()),
        Work::Sync { left, .. } => Some(left.clone()),
        Work::Rename { .. }
        | Work::MultiRename { .. }
        | Work::NewFolder { .. }
        | Work::NewFile { .. }
        | Work::Paste { .. }
        | Work::CreateLinks { .. }
        | Work::Steps(_) => work.place(),
    }
}

/// The folder an operation puts things in, when that is not where it takes them from.
fn to(work: &Work) -> Option<PathBuf> {
    match work {
        Work::Transfer { .. }
        | Work::Extract { .. }
        | Work::Unpack { .. }
        | Work::Compress { .. }
        | Work::Sync { .. } => work.place(),
        _ => None,
    }
}

/// What the action of an operation that ended adds once over: `2 non copiés` when items failed,
/// `41 déplacés` when it stopped before its end. `None` when nothing is to be counted.
pub fn ended_count(
    work: &Work,
    failed: usize,
    stopped: bool,
    done: &[Done],
    deleted: Option<(u64, u64)>,
) -> Option<String> {
    if failed > 0 {
        return Some(match work {
            Work::Check { .. } => super::messages::not_done(work, failed),
            _ => format!(
                "{} {}",
                count_fr(failed as u64),
                super::messages::not_done_word(work, failed > 1)
            ),
        });
    }
    if !stopped {
        return None;
    }
    let [one, many, _] = participles(work);
    let n = match work {
        Work::Delete { .. } => deleted.map(|(n, _)| n)?,
        _ => done_items(work, done)?,
    };
    (n > 0).then(|| format!("{} {}", count_fr(n), if n > 1 { many } else { one }))
}

/// How many of the sources of a transfer, a duplication or a recycling were done; `None` for others.
fn done_items(work: &Work, done: &[Done]) -> Option<u64> {
    let (Work::Transfer { sources, .. }
    | Work::Duplicate { sources, .. }
    | Work::Recycle { sources }) = work
    else {
        return None;
    };
    if sources.len() < 2 {
        return None;
    }
    let gone: HashSet<String> = (done.iter())
        .filter_map(|d| match d {
            Done::Copied { from, .. }
            | Done::Moved { from, .. }
            | Done::Stayed { from, .. }
            | Done::Binned { from, .. } => Some(path::key(from)),
            _ => None,
        })
        .collect();
    let n = (sources.iter()).filter(|s| gone.contains(&path::key(&s.path)));
    Some(n.count() as u64)
}

/// The folders of `paths`, each once, in their order.
fn folders<'a>(paths: impl Iterator<Item = &'a PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut all: Vec<PathBuf> = Vec::new();
    for p in paths {
        if let Some(up) = path::parent(p) {
            // (most often the same as the last: its key is not made again)
            if all.last() != Some(&up) && seen.insert(path::key(&up)) {
                all.push(up);
            }
        }
    }
    all
}

/// `D:\Factures\2019 et \\nas\commun`; past two, how many more. The tooltip names twenty.
fn places(all: &[PathBuf], whole: bool) -> String {
    let named = |n: usize| all.iter().take(n).map(|p| folder(p, whole));
    let most = if whole { 20 } else { 2 };
    let more = all.len().saturating_sub(most);
    let list: Vec<String> = named(most).collect();
    match (list.as_slice(), more) {
        ([.., _], 1..) => format!(
            "{} et {}",
            list.join(", "),
            counted(more, "autre dossier", "autres dossiers")
        ),
        ([before @ .., last], 0) if !before.is_empty() => {
            format!("{} et {last}", before.join(", "))
        }
        _ => list.concat(),
    }
}

fn place(work: &Work, whole: bool) -> String {
    let from = |paths: Vec<PathBuf>, word: &str| match paths.is_empty() {
        true => String::new(),
        false => format!("{word} {}", places(&paths, whole)),
    };
    let of = |sources: &[Source]| folders(sources.iter().map(|s| &s.path));
    match work {
        Work::Transfer { sources, .. }
        | Work::Resume { sources, .. }
        | Work::Recycle { sources } => from(of(sources), "depuis"),
        Work::Duplicate { sources, .. } | Work::Delete { sources, .. } => from(of(sources), "dans"),
        Work::Extract { archive, .. } => format!("depuis {}", name_at(archive, whole)),
        Work::EditArchive { archive, .. } => format!("dans {}", name_at(archive, whole)),
        Work::Unpack { archives, .. } => from(folders(archives.iter()), "depuis"),
        Work::Rename { .. }
        | Work::MultiRename { .. }
        | Work::Sync { .. }
        | Work::NewFolder { .. }
        | Work::NewFile { .. }
        | Work::Paste { .. }
        | Work::CreateLinks { .. }
        | Work::Compress { .. } => from(work.place().into_iter().collect(), "dans"),
        Work::OpenMember { .. }
        | Work::Receive { .. }
        | Work::ReceiveToEdit { .. }
        | Work::SendBack { .. }
        | Work::Check { .. }
        | Work::Steps(_) => String::new(),
    }
}

fn undone(work: &Work, whole: bool) -> String {
    match work {
        Work::Transfer {
            mode: Mode::Move,
            sources,
            ..
        }
        | Work::Recycle { sources } => {
            let from = folders(sources.iter().map(|s| &s.path));
            match (from.as_slice(), sources.as_slice()) {
                ([at], [one]) => {
                    let one = name(&one.name, whole);
                    format!("{one} est revenu dans {}", folder(at, whole))
                }
                ([at], _) => {
                    let (_, many) = noun_of(sources);
                    let n = count_fr(sources.len() as u64);
                    let at = folder(at, whole);
                    format!("les {n} {many} sont revenus dans {at}")
                }
                _ => ALL_BACK.to_string(),
            }
        }
        Work::Rename { .. } => "l’ancien nom est revenu".to_string(),
        Work::MultiRename { .. } => "les anciens noms sont revenus".to_string(),
        Work::CreateLinks { links, .. } => match links.len() {
            1 => "le lien est à la corbeille".to_string(),
            _ => "les liens sont à la corbeille".to_string(),
        },
        Work::Transfer { sources, .. } | Work::Duplicate { sources, .. } => match sources.len() {
            1 => "la copie est à la corbeille".to_string(),
            _ => "les copies sont à la corbeille".to_string(),
        },
        _ => "ce qui avait été créé est à la corbeille".to_string(),
    }
}

/// What was undone of an operation that had not done all it was asked.
pub const ALL_BACK: &str = "tout est revenu à sa place";
/// An operation while its undo is under way.
pub const UNDOING: &str = "annulation en cours";
/// A request refused.
pub const NOTHING_DELETED: &str = "rien n’a été supprimé";
/// The same, of a synchronisation.
pub const NOTHING_CHANGED: &str = "rien n’a été changé";
/// Undone in part, and nothing more of it can be.
pub const REST_FINAL: &str = "le reste ne s’annule plus";
/// The state of a request, at the right of its title.
pub const ASKS: &str = "attend votre réponse";
/// The state of an operation in the queue, at the right of its title.
pub const WAITS: &str = "attend son tour";
/// The state of an operation that ended with errors, at the right of its title.
pub const ERRORS: &str = "des erreurs";

fn no_undo(work: &Work) -> String {
    let why = match work {
        // (its title says « définitivement »)
        Work::Delete { .. }
        | Work::Steps(_)
        | Work::OpenMember { .. }
        | Work::Receive { .. }
        | Work::ReceiveToEdit { .. }
        | Work::SendBack { .. }
        | Work::Check { .. } => {
            return String::new();
        }
        _ => match work.place() {
            Some(at) if path::is_wsl(&at) => "pas de corbeille dans WSL",
            Some(at) if at.to_string_lossy().starts_with(r"\\") => "partage sans corbeille",
            _ => "lecteur sans corbeille",
        },
    };
    format!("ne s’annule pas : {why}")
}

fn asks(work: &Work, whole: bool) -> String {
    match work {
        Work::Transfer {
            mode,
            sources,
            dest,
            ..
        } => {
            let verb = match mode {
                Mode::Copy => "copie",
                Mode::Move => "déplace",
            };
            format!(
                "{verb} {} vers {}",
                what(sources, whole),
                folder(dest, whole)
            )
        }
        Work::Extract { dest, .. } => {
            format!(
                "extrait {} vers {}",
                members(work, whole),
                folder(dest, whole)
            )
        }
        Work::Unpack {
            archives: all,
            dest,
            ..
        } => format!(
            "extrait {} vers {}",
            archives(all, whole),
            folder(dest, whole)
        ),
        Work::Compress { sources, .. } => format!("compresse {}", what(sources, whole)),
        Work::Duplicate { sources, .. } => format!("duplique {}", what(sources, whole)),
        _ => "fait une opération".to_string(),
    }
}

/// The participle of what `work` does: singular, plural, and for « une partie ».
fn participles(work: &Work) -> [&'static str; 3] {
    match work {
        Work::Transfer {
            mode: Mode::Move, ..
        }
        | Work::Resume {
            mode: Mode::Move, ..
        } => ["déplacé", "déplacés", "déplacée"],
        Work::Transfer { .. }
        | Work::Resume { .. }
        | Work::Duplicate { .. }
        | Work::Sync { .. } => ["copié", "copiés", "copiée"],
        Work::Recycle { .. } => [
            "mis à la corbeille",
            "mis à la corbeille",
            "mise à la corbeille",
        ],
        Work::Delete { .. } => ["supprimé", "supprimés", "supprimée"],
        Work::Extract { .. } | Work::Unpack { .. } | Work::OpenMember { .. } => {
            ["extrait", "extraits", "extraite"]
        }
        Work::Receive { .. } | Work::ReceiveToEdit { .. } => ["reçu", "reçus", "reçue"],
        Work::SendBack { .. } => ["renvoyé", "renvoyés", "renvoyée"],
        Work::Compress { .. } => ["compressé", "compressés", "compressée"],
        Work::Rename { .. } | Work::MultiRename { .. } => ["renommé", "renommés", "renommée"],
        Work::NewFolder { .. }
        | Work::NewFile { .. }
        | Work::Paste { .. }
        | Work::CreateLinks { .. } => ["créé", "créés", "créée"],
        Work::Steps(_) => ["annulé", "annulés", "annulée"],
        Work::Check { .. } => ["testé", "testés", "testée"],
        Work::EditArchive { .. } => ["mis à jour", "mis à jour", "mise à jour"],
    }
}

/// What an operation stopped before its end had done: `4 fichiers sur 12 déplacés`. `deleted`: for
/// a deletion, which keeps no list of what it did, how many items were gone, of how many; `None`
/// when it had not begun.
pub fn stopped(work: &Work, done: &[Done], deleted: Option<(u64, u64)>) -> String {
    let [one, many, part] = participles(work);
    let word = |n: u64| if n > 1 { many } else { one };
    let of = |n: u64, total: u64, noun: (&str, &str)| {
        let noun = if n > 1 { noun.1 } else { noun.0 };
        let (n_fr, total) = (count_fr(n), count_fr(total));
        format!("{n_fr} {noun} sur {total} {}", word(n))
    };
    let nothing = format!("rien n’a été {one}");
    if let Work::Delete { .. } = work {
        return match deleted {
            None => nothing,
            // (it stopped before it told how far it was)
            Some((0, _)) => format!("une partie a pu être {part}"),
            Some((n, total)) => of(n, total.max(n), ("élément", "éléments")),
        };
    }
    if done.is_empty() {
        return nothing;
    }
    if let Work::Transfer { sources, .. }
    | Work::Duplicate { sources, .. }
    | Work::Recycle { sources } = work
    {
        let gone: HashSet<String> = (done.iter())
            .filter_map(|d| match d {
                Done::Copied { from, .. }
                | Done::Moved { from, .. }
                | Done::Stayed { from, .. }
                | Done::Binned { from, .. } => Some(path::key(from)),
                _ => None,
            })
            .collect();
        let n = (sources.iter()).filter(|s| gone.contains(&path::key(&s.path)));
        let n = n.count() as u64;
        if n > 0 && sources.len() > 1 {
            return of(n, sources.len() as u64, noun_of(sources));
        }
    }
    format!("une partie est {part}")
}

/// What was left out without an error, as the agent is told: `2 liens ignorés · 3 éléments ignorés,
/// leur nom étant pris`.
pub fn left_out(left: &LeftOut) -> String {
    let n = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
    let links = (left.links > 0).then(|| counted(n(left.links), "lien ignoré", "liens ignorés"));
    let skipped = (left.skipped > 0).then(|| match left.skipped {
        1 => "1 élément ignoré, son nom étant pris".to_string(),
        many => format!("{} éléments ignorés, leur nom étant pris", count_fr(many)),
    });
    let all = links
        .into_iter()
        .chain(skipped)
        .chain(left.no_streams.clone());
    let all: Vec<String> = all.collect();
    all.join(" · ")
}

/// Why a link is among an operation's details.
pub const LINK: &str = "Lien ignoré, avec ce vers quoi il mène.";

/// Where a new archive is, and its size: `dans E:\Sauvegarde, 214 Mo`.
pub fn with_size(place: Said, bytes: u64) -> Said {
    let size = size_fr(bytes);
    Said {
        text: format!("{}, {size}", place.text),
        tip: format!("{}, {size}", place.tip),
    }
}

/// Under a conflict's title: `« rapport.pdf » existe déjà`.
pub fn exists(name: &str) -> Said {
    let name = plain::shown(name);
    Said {
        text: format!("« {} » existe déjà", cut(&name)),
        tip: format!("« {name} » existe déjà"),
    }
}

/// The indicator's label and tip: `Agents : 1 question, 2 opérations en cours`.
pub fn label(asking: u32, running: u32) -> String {
    let asks = (asking > 0).then(|| counted(asking as usize, "demande", "demandes"));
    let runs = (running > 0).then(|| {
        let n = counted(running as usize, "opération", "opérations");
        format!("{n} en cours")
    });
    let both: Vec<String> = asks.into_iter().chain(runs).collect();
    match both.is_empty() {
        true => "Agents : rien en cours".to_string(),
        false => format!("Agents : {}", both.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{OnConflict, PackFormat};
    use crate::settings::PackLevel;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn files(dir: &str, n: usize) -> Vec<Source> {
        let one = |i| Source::new(Path::new(dir), &format!("f{i}.pdf"), false);
        (0..n).map(one).collect()
    }

    fn transfer(mode: Mode, sources: Vec<Source>, dest: &str) -> Work {
        Work::Transfer {
            mode,
            sources,
            dest: p(dest),
            folder: true,
            on_conflict: OnConflict::Ask,
            answers: Vec::new(),
            asked: Vec::new(),
            flat: None,
        }
    }

    fn compress(dest: &str) -> Work {
        Work::Compress {
            sources: vec![Source::new(Path::new(r"D:\"), "photos-noel", true)],
            dest: p(dest),
            format: PackFormat::Zip,
            level: PackLevel::Normal,
            delete_after: false,
        }
    }

    fn title_of(work: &Work) -> String {
        AgentWords::of(work, true).title.text
    }

    /// The titles of the mockup, word for word.
    #[test]
    fn titles_have_a_verb() {
        let copy = transfer(Mode::Copy, files(r"D:\x", 12), r"E:\Sauvegarde");
        assert_eq!(title_of(&copy), r"Copier 12 fichiers → E:\Sauvegarde");
        let moved = transfer(Mode::Move, files(r"D:\x", 12), r"D:\Factures");
        assert_eq!(title_of(&moved), r"Déplacer 12 fichiers → D:\Factures");
        let rename = Work::Rename {
            from: p(r"D:\Factures\scan.pdf"),
            to: p(r"D:\Factures\facture-12.pdf"),
        };
        assert_eq!(title_of(&rename), "Renommer scan.pdf → facture-12.pdf");
        let to_bin = Work::Recycle {
            sources: files(r"D:\x", 4),
        };
        assert_eq!(title_of(&to_bin), "Mettre 4 éléments à la corbeille");
        let delete = |n| Work::Delete {
            sources: files(r"D:\x", n),
            seen: Vec::new(),
        };
        assert_eq!(title_of(&delete(3)), "Supprimer définitivement 3 éléments");
        assert_eq!(title_of(&delete(1)), "Supprimer définitivement f0.pdf");
        assert_eq!(
            title_of(&compress(r"E:\Sauvegarde\photos-noel.zip")),
            "Compresser photos-noel → photos-noel.zip"
        );
        let folder = Work::NewFolder {
            path: p(r"\\nas\commun\Exercice 2026"),
        };
        assert_eq!(title_of(&folder), "Créer le dossier Exercice 2026");
        assert_eq!(
            AgentWords::of(&folder, false).title.text,
            r"Créer le dossier Exercice 2026 → \\nas\commun"
        );
    }

    #[test]
    fn long_names_and_paths_are_cut_and_whole_in_the_tip() {
        let long = "Compte rendu de la réunion du 14 mars, version finale.docx";
        let one = vec![Source::new(Path::new(r"C:\x"), long, false)];
        let to = r"D:\Projets\Clients\Imprimerie des Trois Ponts\Comptes rendus";
        let said = AgentWords::of(&transfer(Mode::Move, one, to), true).title;
        assert_eq!(
            said.text,
            r"Déplacer « Compte rendu de la réuni…version finale.docx » → D:\Projets\…\Comptes rendus"
        );
        assert_eq!(said.tip, format!("Déplacer « {long} » → {to}"));
        assert_eq!(
            folder(Path::new(r"C:\Users\moi\Documents\Téléchargements"), false),
            r"C:\Users\…\Téléchargements"
        );
        assert_eq!(
            folder(
                Path::new(r"C:\Utilisateurs de ce PC\moi\Mes Téléchargements"),
                false
            ),
            r"C:\…\Mes Téléchargements"
        );
        let wsl = r"\\wsl.localhost\Ubuntu\home\projets";
        assert_eq!(folder(Path::new(wsl), false), wsl);
    }

    #[test]
    fn a_name_cannot_pass_for_another() {
        let trap = vec![Source::new(
            Path::new(r"D:\x"),
            "facture\u{202E}fdp.exe",
            false,
        )];
        let said = title_of(&Work::Recycle { sources: trap });
        assert_eq!(said, "Mettre facture[U+202E]fdp.exe à la corbeille");
        assert_eq!(
            exists("a\u{200B}.txt").text,
            "« a[U+200B].txt » existe déjà"
        );
    }

    #[test]
    fn places_name_two_folders_and_count_the_others() {
        let from = |dirs: &[&str]| {
            let one = |d: &&str| Source::new(Path::new(d), "a", false);
            let sources = dirs.iter().map(one).collect();
            let work = Work::Delete {
                sources,
                seen: Vec::new(),
            };
            AgentWords::of(&work, false).place.text
        };
        assert_eq!(
            from(&[r"D:\Factures\2019", r"d:\factures\2019"]),
            r"dans D:\Factures\2019"
        );
        assert_eq!(
            from(&[r"D:\Factures\2019", r"\\nas\commun"]),
            r"dans D:\Factures\2019 et \\nas\commun"
        );
        assert_eq!(
            from(&[r"D:\a", r"D:\b", r"D:\c", r"D:\d"]),
            r"dans D:\a, D:\b et 2 autres dossiers"
        );
        let moved = transfer(Mode::Move, files(r"C:\Scans", 2), r"D:\F");
        assert_eq!(AgentWords::of(&moved, true).place.text, r"depuis C:\Scans");
    }

    #[test]
    fn why_it_is_not_undone() {
        let why = |dest: &str| {
            let work = transfer(Mode::Copy, files(r"D:\x", 2), dest);
            AgentWords::of(&work, false).no_undo
        };
        assert_eq!(
            why(r"\\wsl.localhost\Ubuntu\home"),
            "ne s’annule pas : pas de corbeille dans WSL"
        );
        assert_eq!(
            why(r"\\nas\commun"),
            "ne s’annule pas : partage sans corbeille"
        );
        assert_eq!(why(r"K:\"), "ne s’annule pas : lecteur sans corbeille");
        let work = transfer(Mode::Copy, files(r"D:\x", 2), r"D:\y");
        assert_eq!(AgentWords::of(&work, true).no_undo, "");
    }

    #[test]
    fn what_was_undone() {
        let undone = |work: &Work| AgentWords::of(work, true).undone.text;
        assert_eq!(
            undone(&transfer(Mode::Move, files(r"C:\Scans", 12), r"D:\F")),
            r"les 12 fichiers sont revenus dans C:\Scans"
        );
        assert_eq!(
            undone(&transfer(Mode::Move, files(r"C:\Scans", 1), r"D:\F")),
            r"f0.pdf est revenu dans C:\Scans"
        );
        let mut two = files(r"C:\Scans", 1);
        two.extend(files(r"C:\Autre", 1));
        assert_eq!(undone(&Work::Recycle { sources: two }), ALL_BACK);
        assert_eq!(
            undone(&transfer(Mode::Copy, files(r"C:\Scans", 2), r"D:\F")),
            "les copies sont à la corbeille"
        );
    }

    #[test]
    fn stopped_says_how_much_was_done() {
        let sources = files(r"D:\x", 12);
        let moved: Vec<Done> = (sources.iter().take(4))
            .map(|s| Done::Moved {
                from: s.path.clone(),
                to: p(r"E:\y"),
            })
            .collect();
        let work = transfer(Mode::Move, sources, r"E:\");
        assert_eq!(stopped(&work, &moved, None), "4 fichiers sur 12 déplacés");
        assert_eq!(
            stopped(&work, &moved[..1], None),
            "1 fichier sur 12 déplacé"
        );
        assert_eq!(stopped(&work, &[], None), "rien n’a été déplacé");
        // a deletion never says that nothing is gone when something may be
        let delete = Work::Delete {
            sources: files(r"D:\x", 2),
            seen: Vec::new(),
        };
        assert_eq!(stopped(&delete, &[], None), NOTHING_DELETED);
        assert_eq!(
            stopped(&delete, &[], Some((0, 0))),
            "une partie a pu être supprimée"
        );
        assert_eq!(
            stopped(&delete, &[], Some((3, 40))),
            "3 éléments sur 40 supprimés"
        );
    }

    #[test]
    fn what_was_left_out_and_the_label() {
        let left = |links, skipped| {
            left_out(&LeftOut {
                links,
                links_named: Vec::new(),
                skipped,
                no_streams: None,
            })
        };
        assert_eq!(left(0, 0), "");
        assert_eq!(left(1, 0), "1 lien ignoré");
        assert_eq!(
            left(2, 3),
            "2 liens ignorés · 3 éléments ignorés, leur nom étant pris"
        );
        assert_eq!(label(0, 0), "Agents : rien en cours");
        assert_eq!(label(0, 1), "Agents : 1 opération en cours");
        assert_eq!(label(1, 2), "Agents : 1 demande, 2 opérations en cours");
        assert_eq!(label(2, 0), "Agents : 2 demandes");
    }

    /// The panel tells a permanent deletion by its kind, never by its words.
    #[test]
    fn each_work_has_its_kind() {
        let kind = |work: &Work| AgentWords::of(work, true).kind;
        let delete = Work::Delete {
            sources: files(r"D:\x", 3),
            seen: Vec::new(),
        };
        assert_eq!(kind(&delete), AgentOpKind::DeletePermanently);
        assert_eq!(
            kind(&transfer(Mode::Copy, files(r"D:\x", 1), r"E:\")),
            AgentOpKind::Copy
        );
        assert_eq!(
            kind(&transfer(Mode::Move, files(r"D:\x", 1), r"E:\")),
            AgentOpKind::Move
        );
        let recycle = Work::Recycle {
            sources: files(r"D:\x", 1),
        };
        assert_eq!(kind(&recycle), AgentOpKind::Recycle);
        assert_eq!(kind(&compress(r"E:\a.zip")), AgentOpKind::Compress);
        let folder = Work::NewFolder { path: p(r"D:\x\y") };
        assert_eq!(kind(&folder), AgentOpKind::NewFolder);
        let renamed = Work::MultiRename {
            dir: p(r"D:\x"),
            names: vec![("a.txt".into(), "b.txt".into())],
        };
        assert_eq!(kind(&renamed), AgentOpKind::Rename);
        let links = Work::CreateLinks {
            kind: crate::links::LinkKind::Shortcut,
            dest: p(r"E:\S"),
            links: Vec::new(),
        };
        assert_eq!(kind(&links), AgentOpKind::Link);
        assert_eq!(kind(&Work::Steps(Vec::new())), AgentOpKind::Undo);
        assert_eq!(
            AgentWords::of(&delete, false).undo().kind,
            AgentOpKind::Undo
        );
        let named = |k: AgentOpKind| serde_json::to_string(&k).unwrap();
        assert_eq!(
            named(AgentOpKind::DeletePermanently),
            r#""deletePermanently""#
        );
        assert_eq!(named(AgentOpKind::Link), r#""link""#);
        assert_eq!(named(AgentOpKind::NewFolder), r#""newFolder""#);
    }

    #[test]
    fn an_archive_s_extension() {
        assert_eq!(
            extension(&p(r"E:\S\photos-noel.zip")).as_deref(),
            Some("zip")
        );
        assert_eq!(extension(&p(r"E:\S\a.TAR.GZ")).as_deref(), Some("TAR.GZ"));
        assert_eq!(extension(&p(r"E:\S\a.7z")).as_deref(), Some("7z"));
        assert_eq!(extension(&p(r"E:\S\sans")), None);
        assert_eq!(extension(&p(r"E:\S\.zip")), None);
    }

    #[test]
    fn an_action_has_no_place() {
        let compress = Work::Compress {
            sources: vec![Source::new(Path::new(r"D:\"), "photos-noel", true)],
            dest: p(r"E:\Sauvegarde\photos-noel.zip"),
            format: PackFormat::Zip,
            level: PackLevel::Normal,
            delete_after: false,
        };
        let words = AgentWords::of(&compress, true);
        assert_eq!(words.action.text, "Compresser photos-noel en .zip");
        assert_eq!(words.from, Some(p(r"D:\")));
        assert_eq!(words.to, Some(p(r"E:\Sauvegarde")));
        // from two folders, it has none
        let mut two = files(r"C:\a", 2);
        two.extend(files(r"C:\b", 1));
        let recycle = Work::Recycle { sources: two };
        let words = AgentWords::of(&recycle, true);
        assert_eq!(words.action.text, "Mettre 3 éléments à la corbeille");
        assert_eq!((words.from, words.to), (None, None));
        // Ctrl M: how many, its folder apart
        let names = (1..=6)
            .map(|i| (format!("IMG_{i}.jpg"), format!("Noël {i}.jpg")))
            .collect();
        let renamed = Work::MultiRename {
            dir: p(r"E:\Photos\Noël"),
            names,
        };
        let words = AgentWords::of(&renamed, true);
        assert_eq!(words.action.text, "Renommer 6 éléments");
        assert_eq!((words.from, words.to), (Some(p(r"E:\Photos\Noël")), None));
    }
}
