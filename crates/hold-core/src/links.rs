//! Ctrl Maj F5 (lot 8, spec « Créer un lien »): the four kinds of link, the names they make in
//! the other pane's folder, which kinds Windows allows there and why not, and the window's
//! words. What Windows allows is learnt off the window's thread ([`LinkFacts`]); here it is only
//! read.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::messages::count_fr;
use crate::ops::Source;
use crate::path;

/// A kind of link.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    /// « Raccourci (.lnk) »: a file, which works everywhere, without rights (decision 24).
    #[default]
    Shortcut,
    /// « Lien symbolique ».
    Symbolic,
    /// « Jonction »: a folder only.
    Junction,
    /// « Lien physique »: a file only, on the same volume.
    Hard,
}

impl LinkKind {
    /// The four, in the window's order.
    pub const ALL: [LinkKind; 4] = [
        LinkKind::Shortcut,
        LinkKind::Symbolic,
        LinkKind::Junction,
        LinkKind::Hard,
    ];

    /// Its name in the window.
    pub fn name(self) -> &'static str {
        match self {
            LinkKind::Shortcut => "Raccourci (.lnk)",
            LinkKind::Symbolic => "Lien symbolique",
            LinkKind::Junction => "Jonction",
            LinkKind::Hard => "Lien physique",
        }
    }

    /// Its sentence in the window.
    pub fn says(self) -> &'static str {
        match self {
            LinkKind::Shortcut => {
                "Un petit fichier qui ouvre l’original, comme les raccourcis du Bureau. Il marche partout, sans droits particuliers."
            }
            LinkKind::Symbolic => {
                "Les programmes voient l’original à cette place. Windows le permet en mode développeur ou avec les droits d’administrateur."
            }
            LinkKind::Junction => {
                "Comme un lien symbolique, sans droits particuliers, mais pour un dossier seulement."
            }
            LinkKind::Hard => "Un second nom pour le même fichier, sur le même lecteur.",
        }
    }

    /// `1 raccourci`, `3 liens symboliques`.
    pub fn counted(self, n: usize) -> String {
        let (one, many) = match self {
            LinkKind::Shortcut => ("raccourci", "raccourcis"),
            LinkKind::Symbolic => ("lien symbolique", "liens symboliques"),
            LinkKind::Junction => ("jonction", "jonctions"),
            LinkKind::Hard => ("lien physique", "liens physiques"),
        };
        format!("{} {}", count_fr(n as u64), if n > 1 { many } else { one })
    }
}

/// What Windows allows where the links go, learnt off the window's thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkFacts {
    /// The links' folder is on NTFS: symbolic links, junctions and hard links are possible there.
    pub dest_ntfs: bool,
    /// Windows creates symbolic links for this account: developer mode, or an elevated token
    /// (decision 85).
    pub symlinks: bool,
    /// The volume of the links' folder (`GetVolumePathNameW`), compared without case.
    pub dest_volume: String,
    /// The volume of each source, in their order.
    pub volumes: Vec<String>,
    /// The names of the candidates (of every kind) already in the links' folder, in lower case.
    pub taken: Vec<String>,
}

/// Why `kind` is greyed out for `sources` going into `dest`; `None` when Windows allows it.
/// `facts` is `None` until they are known: then only the shortcut is offered, with no reason.
pub fn refused(
    kind: LinkKind,
    sources: &[Source],
    dest: &Path,
    facts: Option<&LinkFacts>,
) -> Option<String> {
    if kind == LinkKind::Shortcut {
        return None;
    }
    let Some(facts) = facts else {
        return Some(String::new());
    };
    if !facts.dest_ntfs {
        return Some(format!("{} n’est pas en NTFS.", drive(dest)));
    }
    let named = |s: &Source| format!("« {} »", s.name);
    match kind {
        LinkKind::Shortcut => None,
        LinkKind::Symbolic => {
            (!facts.symlinks).then(|| "Windows le refuse sans le mode développeur.".to_string())
        }
        LinkKind::Junction => {
            if let Some(file) = sources.iter().find(|s| !s.is_dir) {
                return Some(format!("{} est un fichier.", named(file)));
            }
            // (a junction points to a folder of a local volume)
            (sources
                .iter()
                .find(|s| s.path.to_string_lossy().starts_with(r"\\")))
            .map(|s| format!("{} est sur un partage réseau.", named(s)))
        }
        LinkKind::Hard => {
            let dir = sources.iter().find(|s| s.is_dir).map(named);
            let elsewhere = (sources.iter().zip(&facts.volumes))
                .find(|(_, v)| !v.eq_ignore_ascii_case(&facts.dest_volume))
                .map(|(s, _)| {
                    format!(
                        "le lien irait sur {} alors que l’original est sur {}",
                        drive(dest),
                        drive(&s.path)
                    )
                });
            match (dir, elsewhere) {
                (Some(d), Some(e)) => Some(format!("{d} est un dossier, et {e}.")),
                (Some(d), None) => Some(format!("{d} est un dossier.")),
                (None, Some(e)) => Some(format!("{}.", capital(&e))),
                (None, None) => None,
            }
        }
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `E:`, or `\\nas\photos` for a share.
fn drive(at: &Path) -> String {
    let root = path::root(at).unwrap_or_else(|| at.to_path_buf());
    let root = root.to_string_lossy();
    root.trim_end_matches('\\').to_string()
}

/// The name of `source`'s link: `budget-2027 - Raccourci.lnk` for a shortcut (the file's name
/// without its last extension, a folder's whole name, as the mockup), else its own name.
pub fn link_name(kind: LinkKind, source: &Source) -> String {
    if kind != LinkKind::Shortcut {
        return source.name.clone();
    }
    let base = match (source.is_dir, source.name.rfind('.')) {
        (false, Some(dot)) if dot > 0 => &source.name[..dot],
        _ => source.name.as_str(),
    };
    format!("{base} - Raccourci.lnk")
}

/// A line of the window: an original and its link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkLine {
    /// The original's name.
    pub from: String,
    /// The link's name.
    pub to: String,
    /// « Ce nom existe déjà dans le dossier. », or two of the links would have it; empty
    /// otherwise.
    pub refusal: String,
}

/// Windows refused a symbolic link while it was being made, though the window offered it
/// (decision 85).
pub const NO_SYMLINK: &str = "Windows refuse le lien symbolique sans le mode développeur.";

/// What already has a name in the links' folder.
pub const TAKEN: &str = "Ce nom existe déjà dans le dossier.";
/// Two of the links would have one name.
pub const TWICE: &str = "Un autre lien de cette liste a déjà ce nom.";

/// The lines of `kind`.
pub fn lines(kind: LinkKind, sources: &[Source], facts: Option<&LinkFacts>) -> Vec<LinkLine> {
    let mut seen = std::collections::HashSet::new();
    (sources.iter())
        .map(|s| {
            let to = link_name(kind, s);
            let key = to.to_lowercase();
            let taken = facts.is_some_and(|f| f.taken.contains(&key));
            let refusal = match (taken, seen.insert(key)) {
                (true, _) => TAKEN,
                (false, false) => TWICE,
                (false, true) => "",
            };
            LinkLine {
                from: s.name.clone(),
                to,
                refusal: refusal.to_string(),
            }
        })
        .collect()
}

/// Every name a link of any kind may take, in lower case: what to look for in the folder.
pub fn candidates(sources: &[Source]) -> Vec<String> {
    let mut all: Vec<String> = (LinkKind::ALL.iter())
        .flat_map(|k| sources.iter().map(move |s| link_name(*k, s).to_lowercase()))
        .collect();
    all.sort();
    all.dedup();
    all
}

/// `Créer un lien vers 2 éléments`.
pub fn title(count: usize) -> String {
    let noun = if count > 1 { "éléments" } else { "élément" };
    format!("Créer un lien vers {} {noun}", count_fr(count as u64))
}

/// `Créer 2 raccourcis`.
pub fn button(kind: LinkKind, count: usize) -> String {
    format!("Créer {}", kind.counted(count))
}

/// The line at the bottom: `2 raccourcis dans E:\Sauvegarde. Ctrl Z les retire.`, or what is
/// refused.
pub fn summary(kind: LinkKind, lines: &[LinkLine], dest: &Path) -> String {
    let bad = lines.iter().filter(|l| !l.refusal.is_empty()).count();
    if bad > 0 {
        let noun = if bad > 1 { "noms" } else { "nom" };
        return format!(
            "{} {noun} déjà pris : rien ne sera créé tant qu’il en reste.",
            count_fr(bad as u64)
        );
    }
    let them = if lines.len() > 1 { "les" } else { "le" };
    let dest = crate::plain::shown(&dest.to_string_lossy());
    format!(
        "{} dans {dest}. Ctrl Z {them} retire.",
        kind.counted(lines.len())
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn src(dir: &str, name: &str, is_dir: bool) -> Source {
        Source::new(Path::new(dir), name, is_dir)
    }

    fn mockup() -> Vec<Source> {
        vec![
            src(r"D:\Documents\Association", "Photos", true),
            src(r"D:\Documents\Association", "budget-2027.xlsx", false),
        ]
    }

    fn facts() -> LinkFacts {
        LinkFacts {
            dest_ntfs: true,
            symlinks: true,
            dest_volume: r"E:\".into(),
            volumes: vec![r"D:\".into(), r"D:\".into()],
            taken: Vec::new(),
        }
    }

    /// The mockup's window, word for word.
    #[test]
    fn the_mockup() {
        let dest = PathBuf::from(r"E:\Sauvegarde");
        let all = mockup();
        let names: Vec<String> = lines(LinkKind::Shortcut, &all, Some(&facts()))
            .into_iter()
            .map(|l| l.to)
            .collect();
        assert_eq!(
            names,
            ["Photos - Raccourci.lnk", "budget-2027 - Raccourci.lnk"]
        );
        assert_eq!(title(2), "Créer un lien vers 2 éléments");
        assert_eq!(button(LinkKind::Shortcut, 2), "Créer 2 raccourcis");
        let shown = lines(LinkKind::Shortcut, &all, Some(&facts()));
        assert_eq!(
            summary(LinkKind::Shortcut, &shown, &dest),
            r"2 raccourcis dans E:\Sauvegarde. Ctrl Z les retire."
        );
        let why = |k| refused(k, &all, &dest, Some(&facts()));
        assert_eq!(why(LinkKind::Shortcut), None);
        assert_eq!(why(LinkKind::Symbolic), None);
        assert_eq!(
            why(LinkKind::Junction).as_deref(),
            Some("« budget-2027.xlsx » est un fichier.")
        );
        assert_eq!(
            why(LinkKind::Hard).as_deref(),
            Some(
                "« Photos » est un dossier, et le lien irait sur E: alors que l’original est sur D:."
            )
        );
    }

    #[test]
    fn what_windows_refuses() {
        let dest = PathBuf::from(r"E:\x");
        let files = vec![src(r"E:\a", "a.txt", false)];
        let mut f = facts();
        f.volumes = vec![r"e:\".into()];
        assert_eq!(refused(LinkKind::Hard, &files, &dest, Some(&f)), None);
        f.symlinks = false;
        assert_eq!(
            refused(LinkKind::Symbolic, &files, &dest, Some(&f)).as_deref(),
            Some("Windows le refuse sans le mode développeur.")
        );
        f.dest_ntfs = false;
        for kind in [LinkKind::Symbolic, LinkKind::Junction, LinkKind::Hard] {
            assert_eq!(
                refused(kind, &files, &dest, Some(&f)).as_deref(),
                Some("E: n’est pas en NTFS.")
            );
        }
        assert_eq!(refused(LinkKind::Shortcut, &files, &dest, Some(&f)), None);
        // until the facts are known, only the shortcut
        assert_eq!(refused(LinkKind::Shortcut, &files, &dest, None), None);
        assert_eq!(
            refused(LinkKind::Junction, &files, &dest, None).as_deref(),
            Some("")
        );
        let mut f = facts();
        f.volumes = vec![r"D:\".into()];
        let one = vec![src(r"D:\a", "a.txt", false)];
        assert_eq!(
            refused(LinkKind::Hard, &one, &dest, Some(&f)).as_deref(),
            Some("Le lien irait sur E: alors que l’original est sur D:.")
        );
        let shared = vec![src(r"\\nas\photos", "2019", true)];
        assert_eq!(
            refused(LinkKind::Junction, &shared, &dest, Some(&facts())).as_deref(),
            Some("« 2019 » est sur un partage réseau.")
        );
    }

    #[test]
    fn names_taken_are_refused_line_by_line() {
        let dest = PathBuf::from(r"E:\S");
        let mut f = facts();
        f.taken = vec!["photos - raccourci.lnk".into()];
        let all = mockup();
        let shown = lines(LinkKind::Shortcut, &all, Some(&f));
        assert_eq!(shown[0].refusal, TAKEN);
        assert_eq!(shown[1].refusal, "");
        assert_eq!(
            summary(LinkKind::Shortcut, &shown, &dest),
            "1 nom déjà pris : rien ne sera créé tant qu’il en reste."
        );
        // `a` and `a.txt` would both give « a - Raccourci.lnk »
        let two = vec![src(r"D:\x", "a", true), src(r"D:\x", "a.txt", false)];
        let shown = lines(LinkKind::Shortcut, &two, Some(&facts()));
        assert_eq!(shown[1].refusal, TWICE);
        assert_eq!(
            candidates(&two),
            ["a", "a - raccourci.lnk", "a.txt"].map(String::from)
        );
    }

    #[test]
    fn one_link_and_the_names() {
        let one = vec![src(r"D:\x", ".profile", false)];
        assert_eq!(
            link_name(LinkKind::Shortcut, &one[0]),
            ".profile - Raccourci.lnk"
        );
        assert_eq!(link_name(LinkKind::Hard, &one[0]), ".profile");
        let shown = lines(LinkKind::Hard, &one, Some(&facts()));
        assert_eq!(
            summary(LinkKind::Hard, &shown, Path::new(r"E:\S")),
            r"1 lien physique dans E:\S. Ctrl Z le retire."
        );
        assert_eq!(title(1), "Créer un lien vers 1 élément");
        assert_eq!(LinkKind::Junction.counted(3), "3 jonctions");
    }
}
